//! [`Breadcrumb<T>`] — hierarchical path navigation that collapses its middle
//! segments into an ellipsis menu when the path is long.
//!
//! # Collapse
//!
//! When the path is longer than `collapse_threshold` (and at least one
//! segment would be hidden), the rendered chrome is:
//!
//! ```text
//! [ path[0], EllipsisChip, path[len-2], path[len-1] ]
//! ```
//!
//! The elided segments are `path[1 .. len-2]` (everything between the first
//! segment and the parent of the current one). Clicking the ellipsis chip
//! opens a popup, anchored below it, that lists the elided segments; clicking
//! an item fires [`Breadcrumb::clicked`] with `(index in path, segment)` — as
//! clicking a visible segment does — and closes the popup. An outside click
//! or Escape closes it too.
//!
//! # Theme
//!
//! Segment text and the chevron separator use the cascade's ink; the chip
//! backgrounds derive from the theme's accent at low alpha.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

#[cfg(any(test, feature = "__test-support"))]
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{EventResult, Key, MouseButton, UiEvent};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{
    AccessibilityPreferences, PseudoStates, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::{EventCtx, MaybeSignal, PaintCtx, Popup, PopupAnchor, Renderable, Widget};

// ─────────────────────────────────────────────────────────────────────────
// Visual constants — match WIDGETS.md §39 + the rest of openapp-widgets
// ─────────────────────────────────────────────────────────────────────────

/// Per-segment chip height in logical pixels.
const SEGMENT_HEIGHT: f32 = 24.0;
// Card `padding-defaults`: the per-segment padding (retired
// `SEGMENT_HORIZ_PAD`, 8) and the gap on each side of a separator (retired
// `SEGMENT_GAP`, 4) are the stock packs `defaults::breadcrumb_segment_padding`
// / `breadcrumb_segment_gap` over the cascade's spacing ramp.
/// Minimum separator slot width in logical pixels.
const CHEVRON_WIDTH: f32 = 8.0;
/// A separator glyph's ink width per logical px of the label font.
const SEPARATOR_INK_PER_EM: f32 = 0.5;
/// The separator glyphs: the one place to swap them.
const SEPARATOR_CHEVRON: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;
/// See [`SEPARATOR_CHEVRON`].
const SEPARATOR_SLASH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::Slash;
/// Ellipsis chip width (fixed — the "…" chip).
const ELLIPSIS_WIDTH: f32 = 24.0;
/// Default segment label font size (logical pixels).
const SEGMENT_FONT_SIZE: f32 = 13.0;
/// Default collapse threshold.
const DEFAULT_COLLAPSE_THRESHOLD: usize = 4;

// ─────────────────────────────────────────────────────────────────────────
// DragPayload — typed drag payload delivered to a segment drop handler
// ─────────────────────────────────────────────────────────────────────────

/// Typed payload delivered to a [`Breadcrumb`] segment's drop handler
/// (internal typed drag-drop).
///
/// It carries the Finder-style set of dragged file-system paths — the
/// canonical "drag files onto a folder segment" gesture (an app's
/// `move_files_into_segment(i, payload)`). It is the concrete
/// `P` of the [`openapp_widget::DropDecl`] impl below, so the runtime's
/// `TypeId` pair-match wires a `DragSource<Payload = DragPayload>` to
/// a breadcrumb segment (a `TypeId`-equality check, NOT an `Any` downcast).
/// The `paths` field keeps the shape concrete and constructible.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct DragPayload {
    /// The dragged file-system paths.
    pub paths: Vec<std::path::PathBuf>,
}

/// The payload of [`Breadcrumb::dropped`] — a compatible drag released over a
/// real segment chip: WHICH segment (`index` into the bound path + a clone of
/// the `segment` value) and WHAT was dropped (`payload`), as one owned event
/// payload.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SegmentDrop<T> {
    /// Index of the target segment in the bound path (at drop time).
    pub index: usize,
    /// The target segment's value.
    pub segment: T,
    /// The dropped paths.
    pub payload: DragPayload,
}

impl DragPayload {
    /// Construct a payload from a set of dragged file-system paths.
    pub fn new(paths: Vec<std::path::PathBuf>) -> Self {
        Self { paths }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// BreadcrumbSeparator — inter-segment separator selection (WIDGETS.md §39)
// ─────────────────────────────────────────────────────────────────────────

/// Inter-segment separator selection for a [`Breadcrumb`].
///
/// Default [`BreadcrumbSeparator::Chevron`] — the direction-sensitive `>`
/// glyph the widget shipped with (mirrors under RTL per
/// [`Breadcrumb::flip_in_rtl`]). Chosen via [`Breadcrumb::separator`] and
/// consumed by the inter-segment paint arm.
#[derive(Default)]
#[non_exhaustive]
pub enum BreadcrumbSeparator {
    /// The default `>` chevron (RTL-mirrors per [`Breadcrumb::flip_in_rtl`]).
    #[default]
    Chevron,
    /// A `/` forward-slash separator (path-style; non-directional, never
    /// mirrored).
    Slash,
    /// A caller-supplied separator widget, produced fresh by the closure
    /// for each separator slot and painted into that slot's reserved rect.
    Custom(Box<dyn Fn() -> Box<dyn Widget>>),
}

// ─────────────────────────────────────────────────────────────────────────
// EllipsisSegmentList<T> — popup body content
// ─────────────────────────────────────────────────────────────────────────

/// Inner widget rendered inside the [`Popup`] when the ellipsis chip is
/// clicked: the bare list of elided segments + the user click callback. The
/// popup body is THE popup panel wrapped around it — the list paints
/// rows only, never its own floor or frame.
pub(crate) struct EllipsisSegmentList<T: Clone + 'static> {
    sizing: openapp_widget::LayoutStyle,
    /// The parent [`Breadcrumb`]'s LIVE `path` signal (a shared handle).
    /// The MouseUp arm re-reads it to guard the dispatch against the
    /// CURRENT path — mirroring the inline chip arm
    /// ([`Breadcrumb::handle`]'s `path.peek().get(idx)`). The snapshot
    /// `items` below may out-run a path that folded below
    /// `collapse_threshold` while the popup was open; the live re-read is
    /// the ONLY route to reject a stale `orig_idx` before it reaches the
    /// documented consumer `navigate_to_depth(i)` (conformance finding #4).
    ///
    /// READ-ONLY by type ([`ReadSignal`], the N2 doctrine): the popup body only
    /// ever `peek`s the path to reject a stale index — it has no business
    /// rewriting the caller's path, and the parent [`Breadcrumb`] itself holds
    /// only a `ReadSignal` (so a `derived(..)` path can flow in).
    path: ReadSignal<Vec<T>>,
    /// Snapshot of the elided segments + their original index in the
    /// path (used to fire `clicked` with `(orig_idx, segment)`).
    items: RefCell<Vec<(usize, T)>>,
    /// The parent Breadcrumb's declared `font_size` (its `Styled` base slot),
    /// forwarded so the popup lists the elided segments at the same size.
    label_font_size: Option<MaybeSignal<openapp_style::FontSize>>,
    /// Label-producing closure shared with the parent Breadcrumb.
    label_fn: Rc<dyn Fn(&T) -> String>,
    /// Leading-glyph closure shared with the parent Breadcrumb, so the
    /// elided segments listed in the
    /// popup carry the same per-element glyph the inline chips do.
    icon_fn: Rc<dyn Fn(&T) -> Option<openapp_paint::Icon>>,
    /// The parent [`Breadcrumb`]'s `clicked` one-shot slot (shared `Rc`) —
    /// `(original_index_in_path, segment)`.
    clicked: Rc<crate::lazy_event::LazyEvent<(usize, T)>>,
    /// Per-item bounds captured on the most recent paint; consumed by
    /// the MouseUp arm in [`Widget::handle`].
    item_bounds: RefCell<Vec<Rect<Committed>>>,
    /// The list's committed box, the frame its accessibility items report in.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The row under the pointer; it moves the cursor below.
    pointer: openapp_widget::ItemPointerState<usize>,
    /// The highlighted row: the arrow keys and the pointer move it, Enter and
    /// Space choose it.
    highlighted: Signal<Option<usize>>,
    /// The parent [`Breadcrumb`]'s `popup_visible` open flag (a shared
    /// signal handle). The MouseUp arm flips it `false` after
    /// firing `clicked` so the popup DISMISSES on an item click
    /// (the collapse contract in the module docs). The shared PopupWhen
    /// controller observes this same Signal and ends the owner popup.
    popup_visible: Signal<bool>,
}

impl<T: Clone + 'static> EllipsisSegmentList<T> {
    fn new(
        path: ReadSignal<Vec<T>>,
        items: Vec<(usize, T)>,
        label_fn: Rc<dyn Fn(&T) -> String>,
        icon_fn: Rc<dyn Fn(&T) -> Option<openapp_paint::Icon>>,
        clicked: Rc<crate::lazy_event::LazyEvent<(usize, T)>>,
        popup_visible: Signal<bool>,
    ) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            path,
            items: RefCell::new(items),
            label_font_size: None,
            label_fn,
            icon_fn,
            clicked,
            item_bounds: RefCell::new(Vec::new()),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            pointer: openapp_widget::ItemPointerState::new(),
            highlighted: Signal::new(None),
            popup_visible,
        }
    }

    /// Choose row `i`: report its segment and close the popup.
    fn choose(&self, i: usize) {
        let Some(orig_idx) = self.items.borrow().get(i).map(|(index, _)| *index) else {
            return;
        };
        // The row's index was captured when the popup opened. The path can have
        // folded since, so report the LIVE segment at that index and nothing
        // when there is none: a consumer that navigates to the depth it is
        // given never receives one past the end. The popup closes either way.
        let live = self.path.peek().get(orig_idx).cloned();
        if let Some(segment) = live {
            self.clicked.fire((orig_idx, segment));
        }
        self.popup_visible.set(false);
    }

    fn step(&self, step: crate::row_cursor::RowStep) {
        let read = self.highlighted.clone();
        let write = self.highlighted.clone();
        let rows = crate::row_cursor::IndexRows(self.items.borrow().len());
        // Every row shows at once, so a page is the whole list.
        crate::row_cursor::RowCursor::bind(
            move |_| read.peek(),
            move |next| {
                write.set_if_changed(next);
            },
            false,
        )
        .step(&rows, step, rows.0.max(1), |_| true);
    }

    fn metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32, Size) {
        let font = crate::typography::font_size(
            theme,
            theme.type_scale.small,
            self.label_font_size.as_ref().map(|value| value.get()),
        );
        let mut height = font;
        let mut width = 152.0_f32;
        for (_, item) in self.items.borrow().iter() {
            let size = crate::typography::label_size(theme, &(self.label_fn)(item), font);
            height = height.max(size.height);
            let icon = if (self.icon_fn)(item).is_some() {
                crate::button::button_icon_box(font) + crate::button::icon_label_gap(theme)
            } else {
                0.0
            };
            width = width.max(size.width + icon + 12.0);
        }
        let row = (height + SEGMENT_HEIGHT - SEGMENT_FONT_SIZE).max(SEGMENT_HEIGHT);
        // w3-38 — rows only: the popup panel around the list adds its frame
        // and padding.
        (
            font,
            row,
            Size {
                width,
                height: row * self.items.borrow().len() as f32,
            },
        )
    }

    fn prepare_rows(&self, theme: &openapp_style::ComputedStyle, bounds: Rect<Committed>) {
        let (_, height, _) = self.metrics(theme);
        let content = bounds;
        *self.item_bounds.borrow_mut() = (0..self.items.borrow().len())
            .map(|i| {
                Rect::new(
                    content.origin.x,
                    content.origin.y + i as f32 * height,
                    content.size.width,
                    height,
                )
            })
            .collect();
    }

    /// `#[doc(hidden)]` __test-support accessor — number of elided items
    /// the popup currently displays.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn __items_len(&self) -> usize {
        self.items.borrow().len()
    }
}

impl<T: Clone + 'static> Renderable for EllipsisSegmentList<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let (font_size, row_height, _) = self.metrics(&ctx.theme);
        // w3-38 — no floor, no frame: the popup panel around the list paints
        // them (it used a see-through `surface` fill and a square border-ink
        // stroke over a rounded fill, off the one panel path).
        let ink = ctx.theme.ink(ctx.app_theme());
        let looks = crate::pseudo_state_paint::popup_list_looks(&ctx.theme, ctx.app_theme());
        let highlighted_row = self.highlighted.get();
        let items = self.items.borrow();
        let popup_content = bounds;
        let mut y = popup_content.origin.y;
        let mut ring_box = bounds;
        for (i, (_orig_idx, seg)) in items.iter().enumerate() {
            let row = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(popup_content.origin.x, y),
                size: Size {
                    width: popup_content.size.width,
                    height: row_height,
                },
            };
            let highlighted = highlighted_row == Some(i);
            openapp_widget::paint_item(
                ctx,
                row,
                0.0,
                openapp_widget::ItemState::default().with_selected(highlighted),
                &looks,
                |_| {},
            );
            let fg = if highlighted {
                looks.selected.ink(ctx.app_theme())
            } else {
                ink
            };
            // Phase 6.2 (icon-sweep B, card p62-09) — leading glyph for
            // the elided segment, mirroring the inline chip paint arm:
            // rasterize via the resource cache, blit LEADING of the label
            // text, and shift the label right by `icon_box + gap`. `None`
            // is byte-identical to the pre-icon-sweep popup row.
            let mut label_x = row.origin.x + 6.0;
            if let Some(icon) = (self.icon_fn)(seg) {
                let icon_box = crate::button::button_icon_box(font_size);
                let icon_dest = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        label_x,
                        row.origin.y + (row_height - icon_box) * 0.5,
                    ),
                    size: Size {
                        width: icon_box,
                        height: icon_box,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    icon_box,
                    icon_box,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(fg),
                ) {
                    ctx.painter.draw_image(&image, icon_dest);
                }
                label_x += icon_box + crate::button::icon_label_gap(&ctx.theme);
            }
            let label = (self.label_fn)(seg);
            let para =
                crate::typography::paragraph(&ctx.theme, ctx.direction, &label, font_size, fg);
            ctx.painter.save();
            ctx.painter.clip_rect(row);
            let band = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(label_x, row.origin.y),
                size: Size {
                    width: (row.origin.x + row.size.width - label_x).max(0.0),
                    height: row_height,
                },
            };
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(band, TextBox::CapBand, Alignment::CenterLeft),
            );
            ctx.painter.restore();
            y += row_height;
            if highlighted {
                ring_box = row;
            }
        }
        // The keyboard focus ring, on the row Enter chooses, or around the
        // whole list while no row is highlighted. It is drawn inside the box so
        // the panel never cuts it, and is empty unless the focus is visible.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        openapp_widget::paint_outline_ring(ctx, ring_box, 0.0, ring.inside());
    }
}

impl<T: Clone + 'static> openapp_widget::Sizable for EllipsisSegmentList<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Clone + 'static> Widget for EllipsisSegmentList<T> {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepare_rows(ctx.theme, bounds);
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.pointer,
                |list: &Self| {
                    Rc::new(crate::row_keys::PositionKeys(list.items.borrow().len()))
                        as Rc<dyn openapp_widget::RowKeys<usize>>
                },
                |list: &Self, _bounds| {
                    openapp_widget::ItemGeometry::rects(list.item_bounds.borrow().clone().into())
                },
            )
            .moves_cursor(&self.highlighted),
        );
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let size = self.metrics(theme).2;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: size.width.min(width.unwrap_or(size.width)),
                    height: size.height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let row = self
                    .item_bounds
                    .borrow()
                    .iter()
                    .position(|r| r.contains(*pos));
                if let Some(row) = row {
                    self.choose(row);
                    return EventResult::Handled;
                }
            }
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } => {
                if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, false) {
                    self.step(step);
                    return EventResult::Handled;
                }
                if matches!(key, Key::Enter | Key::Space) {
                    if let Some(row) = self.highlighted.peek().filter(|_| !*repeat) {
                        self.choose(row);
                    }
                    return EventResult::Handled;
                }
            }
            _ => {}
        }
        EventResult::Ignored
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "EllipsisSegmentList"
    }

    /// The open list takes the keyboard: the popup focuses it.
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::ListBox,
            None,
        ))
    }

    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let painted = self.geometry_bounds.peek().unwrap_or_default();
        let rows = self.item_bounds.borrow();
        let items = self.items.borrow();
        let keys = crate::row_keys::PositionKeys(items.len());
        let nodes: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(i, (_, segment))| {
                openapp_widget::ax_item(
                    &keys,
                    &i,
                    crate::collection_a11y::item_node_full(
                        openapp_a11y::AxRole::ListBoxOption,
                        Some((self.label_fn)(segment)),
                        self.highlighted.peek() == Some(i),
                        None,
                        None,
                    ),
                    rows.get(i)
                        .and_then(|row| crate::collection_a11y::item_rect_local(painted, *row)),
                )
            })
            .collect();
        Some(openapp_widget::ax_items(&keys, nodes))
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default().click(move |_ctx| {
            let keys = crate::row_keys::PositionKeys(self.items.borrow().len());
            if let Some((index, _)) = openapp_widget::row_of_ax_key(&keys, key) {
                self.choose(index);
            }
        })
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

// ─────────────────────────────────────────────────────────────────────────
// Breadcrumb<T>
// ─────────────────────────────────────────────────────────────────────────

struct BreadcrumbChip {
    original: Option<usize>,
    label: String,
    icon: Option<openapp_paint::Icon>,
    rect: Rect<Local>,
    separator: Option<Rect<Local>>,
}
// Borrowed inputs for one pure evaluation; never retained as geometry state.
struct BreadcrumbChipInputs<'a, T> {
    label: &'a dyn Fn(&T) -> String,
    icon: &'a dyn Fn(&T) -> Option<openapp_paint::Icon>,
    declared_font: Option<openapp_style::FontSize>,
    threshold: usize,
    custom_separator: bool,
}
struct BreadcrumbGeometry<T> {
    bounds: Rect<Local>,
    style: openapp_style::ComputedStyle,
    path: Vec<T>,
    chips: Vec<BreadcrumbChip>,
    font: f32,
    row_height: f32,
    separator_width: f32,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum BreadcrumbKey {
    Segment(usize),
    Ellipsis,
}
impl BreadcrumbKey {
    fn of(original: Option<usize>) -> Self {
        original.map_or(Self::Ellipsis, Self::Segment)
    }
}
impl<T> BreadcrumbGeometry<T> {
    fn keys(&self) -> crate::row_keys::ItemKeys<BreadcrumbKey> {
        crate::row_keys::ItemKeys::new(
            self.chips
                .iter()
                .map(|chip| Some(BreadcrumbKey::of(chip.original)))
                .collect(),
        )
    }
    fn item_geometry(
        &self,
        owner: &openapp_widget::GeometryBounds,
    ) -> openapp_widget::ItemGeometry {
        openapp_widget::ItemGeometry::rects(
            self.chips
                .iter()
                .map(|chip| owner.to_committed_visual_rect(owner.visual(self.bounds, chip.rect)))
                .collect::<Vec<_>>()
                .into(),
        )
    }
    fn segment(
        &self,
        owner: &openapp_widget::GeometryBounds,
        point: Point<Local>,
    ) -> Option<usize> {
        let position = self
            .item_geometry(owner)
            .position_at(owner.to_committed(point))?;
        self.chips
            .get(position)?
            .original
            .filter(|&i| i < self.path.len())
    }
}

/// Hierarchical path navigation widget.
///
/// Renders the bound `path: ReadSignal<Vec<T>>` as a sequence of chip
/// segments separated by chevron `>` separators. When
/// `path.len() > collapse_threshold`, the middle segments collapse to
/// an ellipsis chip "…" that opens a `Popup<EllipsisSegmentList<T>>`
/// listing the elided items.
///
/// # Type parameter
///
/// `T: Clone + 'static` — the per-segment payload. The label-producing
/// closure converts `&T` to a display string. Typical instantiations:
/// `Breadcrumb<String>` (raw path components) or
/// `Breadcrumb<PathBuf>` (file-explorer ancestor list).
pub struct Breadcrumb<T: Clone + 'static> {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// styleable-adoption family 4 — the bar's ONE style storage, resolved
    /// over [`openapp_style::defaults::breadcrumb_slots`] per surface through
    /// [`openapp_widget::ItemSurfaces`]: the bar, and the chip under the
    /// pointer.
    slots: StyleSlots<StyleProps>,
    /// The chips' RESTING surface — a kind-typed part over the stock
    /// [`openapp_style::defaults::quiet_fill`]: every chip
    /// wears it at rest, and no state drives it.
    segment_style: openapp_widget::SurfaceStyle,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: MaybeSignal<bool>,
    items: openapp_widget::ItemPointerState<BreadcrumbKey>,
    /// The KEYBOARD cursor: the chip (VISUAL index into
    /// the shared derived chip geometry) the arrows move and Space / Enter activates,
    /// ringed while the breadcrumb holds keyboard focus. Clamped to the live
    /// chips at every read.
    cursor_chip: Signal<usize>,
    /// Read-only handle to the runtime's committed node bounds — the frame
    /// the prepared the shared derived chip geometry share, for the per-chip
    /// accessibility items.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Reactive path signal — the canonical source of truth. The
    /// widget reads the snapshot at paint/layout time via
    /// `path.get()` so a `path.set(new_path)` on the OWNER's handle triggers
    /// re-layout. Held read-only: the breadcrumb only ever reads it, and
    /// taking a [`ReadSignal`] is what lets a `derived(..)` path flow in
    /// (finding N2 — `derived` returns a read-only handle).
    path: ReadSignal<Vec<T>>,
    /// Display-label closure. Consumes `&T` (cheap — no clone) and
    /// returns the user-facing label string.
    label_fn: Rc<dyn Fn(&T) -> String>,
    /// Per-element leading-glyph closure, parallel to [`Self::label_fn`].
    /// Maps `&T -> Option<Icon>`:
    /// when it returns `Some(icon)`, the chip paints the rasterized
    /// [`openapp_paint::Icon`] resource LEADING of the chip label (the
    /// label shifts right by `icon_box + gap`, reserved in the chip-width
    /// measurement so the collapse/overflow math accounts for the glyph).
    /// The closure runs when the chip geometry is rebuilt (the path or the
    /// bounds changed), during measurement, and when the ellipsis popup paints
    /// its list; the derived chip geometry retains the icons it built for
    /// paint. Default `|_| None` (no icons).
    icon_fn: Rc<dyn Fn(&T) -> Option<openapp_paint::Icon>>,
    /// Maximum number of segments to render inline before collapsing
    /// to ellipsis. Default `4`.
    collapse_threshold: usize,
    /// The ellipsis popup panel's override (`.panel_style(..)`).
    panel_style: openapp_widget::SurfaceChrome,
    /// **ONE-SHOT: a segment was clicked** — `(original_index_in_path,
    /// segment)`, fired from the MouseUp arm when a non-ellipsis segment chip
    /// is clicked AND from the ellipsis popup when an elided segment is
    /// chosen. A lazily-minted `Event` slot shared (`Rc`)
    /// with the popup body so both fire sites reach the same event; minted
    /// by [`Self::clicked`].
    clicked: Rc<crate::lazy_event::LazyEvent<(usize, T)>>,
    /// **ONE-SHOT: a compatible drag was released over a real segment chip**
    /// ([`SegmentDrop`] — index, segment, payload; the
    /// "drag-onto-segment" gesture). Shared (`Rc`) with the arena-registered drop
    /// closures; minted by [`Self::dropped`].
    dropped: Rc<crate::lazy_event::LazyEvent<SegmentDrop<T>>>,
    /// The inter-segment separator. Default
    /// [`BreadcrumbSeparator::Chevron`] (the `>` glyph). Read per paint by
    /// the inter-segment arm.
    separator: BreadcrumbSeparator,
    chip_geometry: Rc<openapp_widget::PreparedGeometry<Rc<BreadcrumbGeometry<T>>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    /// Popup state — open/closed signal.
    popup_visible: Signal<bool>,
    popup_host: crate::owner_popup::OwnerPopup,
    /// In-flight popup instance — `Some(_)` while
    /// `popup_visible == true`. Built lazily on first open.
    #[cfg(any(test, feature = "__test-support"))]
    popup: RefCell<Option<Popup>>,
    /// Whether the `>` chevron
    /// separator mirrors horizontally under an RTL base direction. Default
    /// `true` (the direction-sensitive glyph flips under RTL); set `false` via
    /// [`Self::flip_in_rtl`] to keep it in its LTR orientation even under RTL.
    flip_in_rtl: bool,
}

/// House free fn — equivalent to [`Breadcrumb::new`]. Shipped per the house
/// free-fn convention.
pub fn breadcrumb<T: Clone + 'static>(
    path: impl Into<ReadSignal<Vec<T>>>,
    label: impl Fn(&T) -> String + 'static,
) -> Breadcrumb<T> {
    Breadcrumb::new(path, label)
}

impl<T: Clone + 'static> Breadcrumb<T> {
    fn item_keys(&self) -> crate::row_keys::ItemKeys<BreadcrumbKey> {
        self.chip_geometry
            .get()
            .map_or_else(|| crate::row_keys::ItemKeys::new(Vec::new()), |g| g.keys())
    }
    fn item_geometry(&self) -> openapp_widget::ItemGeometry {
        self.chip_geometry.get().map_or_else(
            || openapp_widget::ItemGeometry::rects(Rc::from([])),
            |g| g.item_geometry(&self.geometry_bounds),
        )
    }

    fn paint_to_local_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        if self.chip_geometry.is_reactive() {
            self.geometry_bounds.to_local_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_local_rect(rect)
        }
    }

    fn paint_visual(
        &self,
        ctx: &PaintCtx<'_>,
        region: openapp_geo::space::Rect<openapp_geo::space::Local>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        if self.chip_geometry.is_reactive() {
            self.geometry_bounds.visual(region, rect)
        } else {
            ctx.direction.visual(region, rect)
        }
    }

    fn paint_to_committed_visual_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        if self.chip_geometry.is_reactive() {
            self.geometry_bounds.to_committed_visual_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_committed_visual_rect(rect)
        }
    }

    fn metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32, f32) {
        let font = crate::typography::font_size(
            theme,
            theme.type_scale.small,
            self.declared_font_size().map(|value| value.get()),
        );
        let mut text_height = font;
        let path = self.path.get();
        let indices: Vec<usize> = if should_collapse(path.len(), self.collapse_threshold) {
            vec![0, path.len() - 2, path.len() - 1]
        } else {
            (0..path.len()).collect()
        };
        for index in indices {
            let item = &path[index];
            text_height = text_height
                .max(crate::typography::label_size(theme, &(self.label_fn)(item), font).height);
        }
        // Card glyph-icons: the separator glyphs are icons, so the slot is
        // sized from the label font — an outline chevron / slash inks about
        // half an em wide — never by shaping a symbol as text.
        let sep_width = match self.separator {
            BreadcrumbSeparator::Chevron | BreadcrumbSeparator::Slash => {
                CHEVRON_WIDTH.max(font * SEPARATOR_INK_PER_EM)
            }
            BreadcrumbSeparator::Custom(_) => CHEVRON_WIDTH,
        };
        (
            font,
            (text_height + SEGMENT_HEIGHT - SEGMENT_FONT_SIZE).max(SEGMENT_HEIGHT),
            sep_width,
        )
    }

    fn derive_chips(
        bounds: Rect<Local>,
        style: openapp_style::ComputedStyle,
        path: Vec<T>,
        inputs: BreadcrumbChipInputs<'_, T>,
    ) -> BreadcrumbGeometry<T> {
        let BreadcrumbChipInputs {
            label,
            icon,
            declared_font,
            threshold,
            custom_separator,
        } = inputs;
        let font = crate::typography::font_size(&style, style.type_scale.small, declared_font);
        let indices: Vec<Option<usize>> = if should_collapse(path.len(), threshold) {
            vec![Some(0), None, Some(path.len() - 2), Some(path.len() - 1)]
        } else {
            (0..path.len()).map(Some).collect()
        };
        let mut text_height = font;
        let mut chips: Vec<BreadcrumbChip> = indices
            .into_iter()
            .map(|original| {
                let label = original.map_or_else(|| String::from("…"), |i| label(&path[i]));
                let icon = original.and_then(|i| icon(&path[i]));
                if original.is_some() {
                    text_height =
                        text_height.max(crate::typography::label_size(&style, &label, font).height);
                }
                BreadcrumbChip {
                    original,
                    label,
                    icon,
                    rect: Rect::default(),
                    separator: None,
                }
            })
            .collect();
        let row_height = (text_height + SEGMENT_HEIGHT - SEGMENT_FONT_SIZE).max(SEGMENT_HEIGHT);
        let separator_width = if custom_separator {
            CHEVRON_WIDTH
        } else {
            CHEVRON_WIDTH.max(font * SEPARATOR_INK_PER_EM)
        };
        let gap = openapp_style::defaults::breadcrumb_segment_gap(&style.spacing);
        let mut x = bounds.origin.x;
        for (i, chip) in chips.iter_mut().enumerate() {
            if i > 0 {
                chip.separator = Some(Rect::new(
                    x + gap,
                    bounds.origin.y,
                    separator_width,
                    row_height,
                ));
                x += separator_width + 2.0 * gap;
            }
            let width = if chip.original.is_none() {
                chip_width(&style, &chip.label, font).max(ELLIPSIS_WIDTH)
            } else {
                chip_width(&style, &chip.label, font)
                    + if chip.icon.is_some() {
                        crate::button::button_icon_box(font) + crate::button::icon_label_gap(&style)
                    } else {
                        0.0
                    }
            };
            chip.rect = Rect::new(x, bounds.origin.y, width, row_height);
            x += width;
        }
        BreadcrumbGeometry {
            bounds,
            style,
            path,
            chips,
            font,
            row_height,
            separator_width,
        }
    }

    /// **Mechanism B intrinsic (the un-clamped natural width).**
    /// The breadcrumb's natural row width: the visible-chip widths (after
    /// collapse) + inter-segment gaps + chevrons, BEFORE the `c.max` clamp.
    /// Measured from the live role/override and shaped labels. Shared by
    /// `Renderable::layout` (which clamps it to `c.max.width`) and the
    /// `measure_context` closure (which clamps it to the proposed width),
    /// so the live measure and the first-class style source never drift.
    /// Reads the `path` signal — call inside an active `SignalScope`.
    fn breadcrumb_natural_width(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        let (font_size, _, separator_width) = self.metrics(theme);
        let path = self.path.get();
        let collapses = should_collapse(path.len(), self.collapse_threshold);
        let n_visible_chips = if collapses { 4 } else { path.len() };
        if n_visible_chips == 0 {
            return 0.0;
        }
        // Phase 6.2 (icon-sweep B, card p62-09) — a chip whose
        // `icon_fn(&T)` returns `Some` reserves `icon_box + gap` on top of
        // its label width, mirroring the paint arm so the
        // overflow/collapse threshold math accounts for the glyph. A chip
        // with no icon is unchanged.
        let chip_w = |seg: &T| -> f32 {
            let base = chip_width(theme, &(self.label_fn)(seg), font_size);
            if (self.icon_fn)(seg).is_some() {
                base + crate::button::button_icon_box(font_size)
                    + crate::button::icon_label_gap(theme)
            } else {
                base
            }
        };
        let mut visual_chips: Vec<f32> = Vec::with_capacity(n_visible_chips);
        if collapses {
            visual_chips.push(chip_w(&path[0]));
            visual_chips.push(chip_width(theme, "…", font_size).max(ELLIPSIS_WIDTH));
            let parent_idx = path.len() - 2;
            visual_chips.push(chip_w(&path[parent_idx]));
            let cur_idx = path.len() - 1;
            visual_chips.push(chip_w(&path[cur_idx]));
        } else {
            for seg in path.iter() {
                visual_chips.push(chip_w(seg));
            }
        }
        let mut total_w = 0.0_f32;
        for (i, w) in visual_chips.iter().enumerate() {
            if i > 0 {
                let gap = openapp_style::defaults::breadcrumb_segment_gap(&theme.spacing);
                total_w += gap + separator_width + gap;
            }
            total_w += w;
        }
        total_w
    }

    /// The declared `font_size` of the `Styled` base slot, if any.
    fn declared_font_size(&self) -> Option<&MaybeSignal<openapp_style::FontSize>> {
        // Through the runtime's door onto the declared properties (the Badge
        // precedent), never a slot field.
        self.style_properties()
            .and_then(|declared| declared.font_size.as_ref())
    }

    /// Style the chips' RESTING surface (the kind-typed SURFACE part): fill,
    /// border, radius and shadow over the stock quiet fill at the `md` radius.
    /// The pointer look of a chip is the widget's `hover` / `active` slots.
    /// A [`FillStyle`](openapp_widget::FillStyle): a chip's insets and row
    /// height are theme tokens the measure shares, so the kind has no padding.
    pub fn segment_style(mut self, style: openapp_widget::FillStyle) -> Self {
        self.segment_style = style.into();
        self
    }

    /// Disable the breadcrumb: its chips take no pointer input
    /// and the runtime dims it in one layer. Accepts a static value or a
    /// signal.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Construct a new Breadcrumb bound to the given path signal, each
    /// segment shown as `label(segment)`. The label closure runs when the chip
    /// geometry is rebuilt (the path or the bounds changed) and when the
    /// ellipsis popup paints its list; signal reads inside it invalidate that
    /// shared result. Default `collapse_threshold = 4`.
    pub fn new(
        path: impl Into<ReadSignal<Vec<T>>>,
        label: impl Fn(&T) -> String + 'static,
    ) -> Self {
        let path = path.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            slots: StyleSlots::default(),
            segment_style: openapp_widget::SurfaceStyle::new(),
            is_disabled: MaybeSignal::value(false),
            items: openapp_widget::ItemPointerState::new(),
            cursor_chip: Signal::new(0),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            chip_geometry: Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            path,
            label_fn: Rc::new(label),
            // Phase 6.2 (icon-sweep B, p62-09) — default `None`-returning
            // closure keeps every existing breadcrumb byte-identical.
            icon_fn: Rc::new(|_| None),
            collapse_threshold: DEFAULT_COLLAPSE_THRESHOLD,
            panel_style: openapp_widget::SurfaceChrome::default(),
            clicked: Rc::new(crate::lazy_event::LazyEvent::new()),
            dropped: Rc::new(crate::lazy_event::LazyEvent::new()),
            separator: BreadcrumbSeparator::Chevron,
            popup_visible: Signal::new(false),
            popup_host: Default::default(),
            #[cfg(any(test, feature = "__test-support"))]
            popup: RefCell::new(None),
            // P5.0-i18n C6/B2c — direction-sensitive chevron mirrors under RTL
            // by default; opt out via `.flip_in_rtl(false)`.
            flip_in_rtl: true,
        }
    }

    /// Install the per-element leading-glyph closure, parallel to the label
    /// closure [`breadcrumb`] takes. The closure runs when the chip geometry is rebuilt
    /// (the path or the bounds changed), during measurement, and when the
    /// ellipsis popup paints its list, so keep it cheap and pure; when it
    /// returns `Some(icon)`, the chip paints the rasterized glyph LEADING of
    /// the label (the label shifts right by `icon_box + gap`, reserved in the
    /// chip-width measurement).
    pub fn icon(mut self, f: impl Fn(&T) -> Option<openapp_paint::Icon> + 'static) -> Self {
        self.icon_fn = Rc::new(f);
        self
    }

    /// Override the ellipsis popup's panel: its background, border, radius,
    /// shadow and padding. The panel always paints; unset fields keep
    /// the popup panel's defaults — the opaque surface floor, the rule-ink
    /// frame, `radius.lg`, the popup padding. Supplied fields can be reactive.
    /// The same builder name as `Dropdown::panel_style`.
    pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.panel_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Override the collapse threshold. When `path.len() > n`, the
    /// middle segments collapse to an ellipsis chip. Default `4`.
    pub fn collapse_threshold(mut self, n: usize) -> Self {
        // Programmer-error shape: a threshold of 0 would always
        // collapse, which is non-sensical. Clamp to a minimum of 2
        // (the smallest meaningful breadcrumb shape — first +
        // current). Matches the WIDGETS.md §39 invariant ("the first
        // and last segment are always visible").
        self.collapse_threshold = n.max(2);
        self
    }

    /// Opt OUT of RTL chevron
    /// mirroring for this breadcrumb's `>` separator glyph. Default `true` (the
    /// chevron mirrors horizontally under an RTL base direction so it points
    /// toward the logical-next chip). Pass `false` to keep the separator in its
    /// LTR orientation even under RTL — e.g. a breadcrumb whose separator the
    /// app treats as a non-directional symbol.
    pub fn flip_in_rtl(mut self, flip: bool) -> Self {
        self.flip_in_rtl = flip;
        self
    }

    /// **ONE-SHOT event: a segment was clicked**, fired with
    /// `(index_in_path, segment)` when the user clicks a real segment chip OR
    /// an elided segment in the popup body. An [`Event<(usize, T)>`] the consumer hears with
    /// [`listen`](Event::listen) (delivered in the flush's effect phase, for as long as the scope
    /// that listened lives) — the documented consumer is `navigate_to_depth(index)`.
    pub fn clicked(&self) -> Event<(usize, T)>
    where
        T: Send,
    {
        self.clicked.get()
    }

    /// Select the inter-segment separator. Default
    /// [`BreadcrumbSeparator::Chevron`] (the `>` glyph, RTL-mirrored per
    /// [`Self::flip_in_rtl`]). [`BreadcrumbSeparator::Slash`] renders a
    /// non-directional `/`; [`BreadcrumbSeparator::Custom`] paints the
    /// closure's widget into each separator slot.
    // pub fn separator(self, separator: BreadcrumbSeparator) -> Self
    pub fn separator(mut self, separator: BreadcrumbSeparator) -> Self {
        self.separator = separator;
        self
    }

    /// **ONE-SHOT event: a compatible drag was released over a real
    /// (non-ellipsis) segment chip**,
    /// fired with a [`SegmentDrop`] — the segment index, the segment value,
    /// and the [`DragPayload`]. The runtime hit-tests the release point to
    /// the segment, then fires. An [`Event`] the consumer hears with
    /// [`listen`](Event::listen); delivered in the flush's effect phase.
    pub fn dropped(&self) -> Event<SegmentDrop<T>>
    where
        T: Send,
    {
        self.dropped.get()
    }

    /// Resolve the current logical chip through the owner's live direction.
    /// Drop positions are already owner-local; no second origin is stored.
    #[cfg(test)]
    fn segment_index_at_local(&self, local_pos: Point<Local>) -> Option<usize> {
        let index = self
            .chip_geometry
            .get()?
            .segment(&self.geometry_bounds, local_pos)?;
        self.path.peek().get(index).map(|_| index)
    }

    /// Core drop dispatch shared by [`openapp_widget::DropDecl`]: resolve the real
    /// segment under the target-LOCAL `local_pos`, then fire the installed
    /// [`Self::dropped`] handler with `(index, &segment, payload)`. Ctx-free
    /// so it is directly unit-testable; the trait method just forwards. A
    /// position over the ellipsis chip / outside every chip is a no-op.
    #[cfg(test)]
    fn dispatch_segment_drop(&self, local_pos: Point<Local>, payload: &DragPayload) {
        if let Some(idx) = self.segment_index_at_local(local_pos) {
            // Geometry identifies the hit; activation validates against the
            // current model, which may have changed before the next frame.
            if let Some(seg) = self.path.peek().get(idx) {
                self.dropped.fire(SegmentDrop {
                    index: idx,
                    segment: seg.clone(),
                    payload: payload.clone(),
                });
            }
        }
    }

    /// `#[doc(hidden)]` __test-support — read the popup-visible flag.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __popup_visible(&self) -> bool {
        self.popup_visible.peek()
    }

    /// `#[doc(hidden)]` __test-support — borrow the in-flight popup
    /// (if currently open). Returns `None` when the ellipsis popup
    /// is closed. The borrow guard mirrors `RefCell::borrow`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __popup_for_test(&self) -> std::cell::Ref<'_, Option<Popup>> {
        self.popup.borrow()
    }

    /// `#[doc(hidden)]` __test-support — borrow the in-flight popup's ellipsis
    /// list (built, not yet mounted) as a widget, to paint or dispatch to it.
    /// `None` when the popup is closed.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __ellipsis_list_for_test(&self) -> Option<std::cell::Ref<'_, dyn Widget>> {
        std::cell::Ref::filter_map(self.popup.borrow(), |popup| {
            let list = popup
                .as_ref()?
                .content_as::<crate::popup_panel::PopupPanel<EllipsisSegmentList<T>>>()?
                .pending_child()?;
            Some(list as &dyn Widget)
        })
        .ok()
    }

    /// `#[doc(hidden)]` __test-support — the number of path elements the
    /// in-flight popup's ellipsis list holds (built, not yet mounted). `None`
    /// when the popup is closed.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __ellipsis_items_len_for_test(&self) -> Option<usize> {
        let popup = self.popup.borrow();
        let list = popup
            .as_ref()?
            .content_as::<crate::popup_panel::PopupPanel<EllipsisSegmentList<T>>>()?
            .pending_child()?;
        Some(list.__items_len())
    }

    /// `#[doc(hidden)]` __test-support — open the ellipsis popup
    /// without driving a synthetic MouseUp event.
    ///
    /// Returns `Err(())` if the path is short enough that no
    /// ellipsis chip would render.
    ///
    /// **cfg-gated test backdoor.** The
    /// production mount path uses the real ellipsis trigger's PopupWhen;
    /// this
    /// backdoor remains for crate-local breadcrumb tests that
    /// assert on the widget-local `self.popup` storage shape
    /// (`__popup_for_test`, `__popup_visible`). Gated with
    /// `#[cfg(any(test, feature = "__test-support"))]`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    // `Result<(), ()>` is intentional: this `#[doc(hidden)]` test backdoor
    // only signals popup-built / not-built (presence, not a typed error).
    // A bespoke error enum for a test helper would be noise (clippy 1.96
    // result_unit_err).
    #[allow(clippy::result_unit_err)]
    pub fn __open_ellipsis_popup_for_test(&self) -> Result<(), ()> {
        let popup = self.build_ellipsis_popup().ok_or(())?;
        *self.popup.borrow_mut() = Some(popup);
        self.popup_visible.set(true);
        Ok(())
    }

    /// `#[doc(hidden)]` __test-support — count of chips currently
    /// rendered (after applying the collapse algorithm).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __chip_count(&self) -> usize {
        self.chip_geometry
            .get()
            .map_or(0, |geometry| geometry.chips.len())
    }

    /// Test snapshot of the same fresh factory used by the mounted PopupWhen.
    /// Returns None when the current path needs no ellipsis. Production owns
    /// no snapshot slot; the cfg-gated helper retains it for existing fixtures.
    #[cfg(any(test, feature = "__test-support"))]
    fn build_ellipsis_popup(&self) -> Option<Popup> {
        (self.popup_factory())()
    }

    fn popup_factory(&self) -> Rc<dyn Fn() -> Option<Popup>> {
        let path_source = self.path.clone();
        let threshold = self.collapse_threshold;
        let label_fn = Rc::clone(&self.label_fn);
        let icon_fn = Rc::clone(&self.icon_fn);
        let clicked = Rc::clone(&self.clicked);
        let open = self.popup_visible.clone();
        let font = self.declared_font_size().cloned();
        let geometry_source = Rc::clone(&self.chip_geometry);
        let geometry_owner = self.geometry_bounds.clone();
        let panel_style = self.panel_style.style.clone();
        Rc::new(move || {
            let path = path_source.peek();
            if !should_collapse(path.len(), threshold) {
                // Either at/under threshold OR the elided set path[1..len-2]
                // would be empty (the len==3/threshold==2 smallest-collapse
                // case) — no ellipsis chip, hence no popup. Gated in lockstep
                // with `breadcrumb_natural_width` + `paint`.
                return None;
            }
            // Elided range: path[1 .. len-2]. (`first, …, parent,
            // current` shape per the collapse-algorithm contract.)
            let elided_start = 1usize;
            let elided_end = path.len().saturating_sub(2);
            let mut items: Vec<(usize, T)> = Vec::with_capacity(elided_end - elided_start);
            for (orig_idx, seg) in path
                .iter()
                .enumerate()
                .skip(elided_start)
                .take(elided_end - elided_start)
            {
                items.push((orig_idx, seg.clone()));
            }
            let mut body = EllipsisSegmentList::new(
                path_source.clone(),
                items,
                label_fn.clone(),
                icon_fn.clone(),
                Rc::clone(&clicked),
                open.clone(),
            );
            body.label_font_size = font.clone();
            // Card `w3-37` — the list drops from the "…" chip that opened it,
            // not from the breadcrumb's left edge: the x offset is the ellipsis
            // chip's live position in the shared geometry used by paint.
            let geometry = geometry_source.clone();
            let owner = geometry_owner.clone();
            let anchor_region = openapp_widget::PopupRegion::new(owner.clone(), move |bounds| {
                let layout = geometry.get()?;
                let chip = layout.chips.iter().find(|chip| chip.original.is_none())?;
                let physical = owner.to_local_rect(
                    owner.to_committed_visual_rect(owner.visual(layout.bounds, chip.rect)),
                );
                // Preserve the old Below offset and full owner height/width. The
                // offset used to be stored at open; it now follows the live region.
                let delta = if owner.direction()?.is_rtl() {
                    -physical.origin.x
                } else {
                    physical.origin.x
                };
                Some(bounds.offset(delta, 0.0))
            });
            // w3-38 — the list occludes the page: it sits in THE popup panel,
            // `panel_style` its override.
            let body = crate::popup_panel::PopupPanel::new(
                body,
                openapp_widget::SurfaceChrome::new(panel_style.clone()),
            );
            let popup = Popup::new(body)
                .anchor(PopupAnchor::below())
                .anchor_region(anchor_region)
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true)
                .autofocus();
            Some(popup)
        })
    }
}

impl<T: Clone + 'static> Renderable for Breadcrumb<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let geometry = self
            .chip_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let (font_size, row_height, separator_width) =
            (geometry.font, geometry.row_height, geometry.separator_width);
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        // P4.22 §3.7 AP#15 BINDING (HOVER) + AP#11 (PRESSED/FOCUS/
        // DISABLED) — pseudo-state-bit read at the top of the paint
        // body (canonical `button.rs:585-590` pattern).
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        // styleable-adoption family 4 — the ONE slot stack resolved per
        // surface through the shared item resolver: `bar` is the breadcrumb's
        // own box (stock: transparent, `radius.lg`) and carries the label ink;
        // `pointer` is the chip under the live pointer (a wash). A breadcrumb
        // is not focusable and has no ON state, so neither rung is resolved.
        let pointer = self.items.pointer_signal().get();
        let surfaces = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &self.slots,
            &openapp_style::defaults::breadcrumb_slots(ctx.app_theme()),
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(pointer.hovered.is_some() && !psr.disabled())
                .with_active(pointer.active.is_some() && !psr.disabled())
                .with_disabled(psr.disabled())
                .with_pressed(pointer.active.is_some() && psr.pressed() && !psr.disabled()),
        );
        let bar_look = &surfaces.base;
        let pointer_look = &surfaces.pointer;
        let bar_surface = openapp_widget::ResolvedSurface::of(bar_look, ctx.app_theme());
        openapp_widget::paint_resolved_surface(ctx, bounds, bar_look.corner_radius, &bar_surface);
        // U4-2b: no whole-bar fallback; an ItemHost key owns each pointer wash.
        // A disabled breadcrumb's dim is the runtime's one layer (card w3-03),
        // not a per-ink alpha here. The labels take the bar's resolved ink.
        let fg = bar_look.ink(ctx.app_theme());
        let pointer_fg = pointer_look
            .as_ref()
            .map_or(fg, |look| look.ink(ctx.app_theme()));
        // Card `w3-03`: every segment chip wears it at rest (no pointer state
        // drives it), so its fill is a declared fill, not a wash; it was the
        // inherited text ink @ 24. The chip's only separation from the page
        // is its fill, so it is THE quiet fill (the neutral fill lifted to
        // the quiet bar — the owner's sheet-3 pick). The separator is THE
        // secondary ink on the bar's surface.
        let chip_bg = self.segment_style.resolve_background(
            openapp_style::defaults::quiet_fill(ctx.app_theme()),
            ctx.app_theme(),
        );
        let chevron_color =
            openapp_style::defaults::muted_ink(ctx.app_theme(), openapp_style::GroundRole::Surface)
                .resolve(ctx.app_theme());
        // P5.0-i18n C6/B2c (p5i18n-21) — under an RTL base direction the
        // direction-sensitive `>` separator mirrors horizontally (about its own
        // glyph box center), unless this breadcrumb opted out via
        // `.flip_in_rtl(false)`. Read once here (the per-frame resolved
        // direction the runtime threaded onto `ctx`) so the borrow of
        // `ctx.painter` in the chevron draw below does not conflict.
        let mirror_chevron = ctx.direction.is_rtl() && self.flip_in_rtl;

        if geometry.chips.is_empty() {
            ctx.painter.restore();
            return;
        }
        let cursor = self
            .cursor_chip
            .get()
            .min(geometry.chips.len().saturating_sub(1));
        let mut cursor_rect: Option<(Rect<Committed>, f32)> = None;
        for (i, chip) in geometry.chips.iter().enumerate() {
            let label = &chip.label;
            let x = chip.separator.map_or(chip.rect.origin.x, |r| r.origin.x) + bounds.origin.x;
            let y = bounds.origin.y + chip.rect.origin.y;
            if i > 0 {
                // Inter-segment separator (WIDGETS.md §39), selected by
                // `self.separator`. The glyph reads as a secondary element:
                // theme color at moderate alpha, drawn at the mid-y of the
                // reserved `separator_width` slot.
                // Card glyph-icons: the separator is a template icon centred
                // in its slot. Measured chip widths can place the slot between
                // device pixels.
                let sep_center = openapp_geo::space::Point::new(
                    self.paint_to_committed_visual_rect(
                        ctx,
                        self.paint_visual(
                            ctx,
                            self.paint_to_local_rect(ctx, bounds),
                            self.paint_to_local_rect(ctx, Rect::new(x, y, separator_width, 0.0)),
                        ),
                    )
                    .origin
                    .x + separator_width * 0.5,
                    y + row_height * 0.5,
                );
                let side = crate::glyph_icon::glyph_side(font_size);
                match &self.separator {
                    BreadcrumbSeparator::Chevron => {
                        // P5.0-i18n C6/B2c — mirror the chevron about its own
                        // box center under RTL; the LABEL draw below is NOT
                        // mirrored (icon-vs-label asymmetry — labels reorder
                        // via base direction, never canvas-mirrored).
                        crate::glyph_icon::draw_glyph_icon(
                            ctx.painter,
                            ctx.scale_factor,
                            SEPARATOR_CHEVRON,
                            sep_center,
                            side,
                            chevron_color,
                            mirror_chevron,
                        );
                    }
                    BreadcrumbSeparator::Slash => {
                        // `/` is a non-directional path separator — drawn
                        // straight, never RTL-mirrored.
                        crate::glyph_icon::draw_glyph_icon(
                            ctx.painter,
                            ctx.scale_factor,
                            SEPARATOR_SLASH,
                            sep_center,
                            side,
                            chevron_color,
                            false,
                        );
                    }
                    // Custom separator widgets are mounted item children; this
                    // standalone own-body sampler does not paint their subtree.
                    BreadcrumbSeparator::Custom(_) => {}
                }
            }
            // Phase 6.2 (icon-sweep B, card p62-09) — per-element leading
            // glyph. A non-ellipsis chip whose `icon_fn(&T)` returns
            // `Some(icon)` reserves `icon_box + gap` in its chip width
            // (so the overflow/collapse math accounts for the glyph),
            // paints the rasterized glyph LEADING of the label, and shifts
            // the label right by `icon_box + gap`. The ellipsis chip never
            // carries an icon. When `None`, the chip is byte-identical to
            // the pre-icon-sweep text-only chip.
            let chip_icon = chip.icon.as_ref();
            let chip_rect = self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(ctx, geometry.bounds, chip.rect),
            );
            let chip_radius = ctx.app_theme().radius.md;
            if i == cursor {
                cursor_rect = Some((
                    chip_rect,
                    self.segment_style
                        .resolve_corner_radius(chip_radius, &ctx.theme.radius),
                ));
            }
            self.segment_style
                .paint_box(ctx, chip_rect, &chip_bg, chip_radius);
            let (hovered, active) = pointer.of(&BreadcrumbKey::of(chip.original));
            let on_this_chip = (hovered || active) && !psr.disabled();
            openapp_widget::paint_item(
                ctx,
                chip_rect,
                self.segment_style
                    .resolve_corner_radius(chip_radius, &ctx.theme.radius),
                openapp_widget::ItemState::default()
                    .with_hovered(hovered && !psr.disabled())
                    .with_active(active && !psr.disabled())
                    .with_disabled(psr.disabled()),
                &surfaces,
                |_| {},
            );
            let fg = if on_this_chip { pointer_fg } else { fg };
            let chip_content = openapp_geo::ContentInsets::new(
                openapp_style::defaults::breadcrumb_segment_padding(&geometry.style.spacing),
            )
            .content_rect(chip_rect);
            let mut label_x = chip_content.origin.x;
            if let Some(icon) = chip_icon {
                let icon_box = crate::button::button_icon_box(font_size);
                let icon_dest = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        label_x,
                        chip_rect.origin.y + (row_height - icon_box) * 0.5,
                    ),
                    size: Size {
                        width: icon_box,
                        height: icon_box,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    icon_box,
                    icon_box,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(fg),
                ) {
                    let icon_dest = self.paint_to_committed_visual_rect(
                        ctx,
                        self.paint_visual(
                            ctx,
                            self.paint_to_local_rect(ctx, chip_content),
                            self.paint_to_local_rect(ctx, icon_dest),
                        ),
                    );
                    ctx.painter.draw_image(&image, icon_dest);
                }
                label_x += icon_box + crate::button::icon_label_gap(&geometry.style);
            }
            let para =
                crate::typography::paragraph(&geometry.style, ctx.direction, label, font_size, fg);
            ctx.painter.save();
            ctx.painter.clip_rect(chip_content);
            let band = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(label_x, chip_rect.origin.y),
                size: Size {
                    width: (chip_rect.origin.x + chip_rect.size.width - label_x).max(0.0),
                    height: row_height,
                },
            };
            let band = self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, chip_content),
                    self.paint_to_local_rect(ctx, band),
                ),
            );
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(
                    band,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                ),
            );
            ctx.painter.restore();
        }
        ctx.painter.restore();
        // w3-19 (family 4) — THE keyboard focus ring on the CURSOR chip (the
        // one Space / Enter activates), through the one ring painter, drawn
        // inside the chip so the bar's clip never cuts it. Keyboard-only:
        // `default_focus_ring` is empty unless the focus is visible.
        if let Some((rect, radius)) = cursor_rect {
            let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
            openapp_widget::paint_outline_ring(ctx, rect, radius, ring.inside());
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// DropTarget<DragPayload> — drag-onto-segment (WIDGETS.md §39 / ARCH §3.7)
// ─────────────────────────────────────────────────────────────────────────

impl<T: Clone + 'static> openapp_widget::Sizable for Breadcrumb<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Clone + 'static> Breadcrumb<T> {}

/// styleable-adoption family 4 — the breadcrumb's one style storage styles
/// its BAR, per surface (through [`openapp_widget::ItemSurfaces`]): the base
/// slot is the bar's own box (stock: transparent at `radius.lg`) and, as
/// `color`, the labels' ink; `hover` / `active` wash the ONE chip under the
/// pointer; `disabled` is the one dim. The chips' resting surface is the
/// [`Breadcrumb::segment_style`] part. Rejected: `focus` and `outline` (not
/// focusable), `selected` (a path has no ON segment), `padding` (the chip
/// insets are tokens), `border` and `shadow` (the bar paints neither).
impl<T: Clone + 'static> Styleable for Breadcrumb<T> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::CornerRadius
                | StyleTarget::Hover
                | StyleTarget::Active
                | StyleTarget::Disabled
        )
    }
}

impl<T: Clone + 'static> Breadcrumb<T> {
    /// Activate the chip at VISUAL index `visual_i` — the ONE path a primary
    /// click and Space / Enter share: a segment fires [`Self::clicked`] with
    /// its original index; the ellipsis chip opens the collapsed-segment
    /// popup.
    fn activate_chip(&self, _ctx: &mut EventCtx<'_>, visual_i: usize) {
        let Some(geometry) = self.chip_geometry.get() else {
            return;
        };
        let orig = geometry.chips.get(visual_i).map(|chip| chip.original);
        match orig {
            Some(Some(idx)) => {
                if let Some(seg) = self.path.peek().get(idx).cloned() {
                    self.clicked.fire((idx, seg));
                }
            }
            Some(None) => {
                self.popup_visible.set_if_changed(true);
            }
            None => {}
        }
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + 'static> openapp_widget::Accessible for Breadcrumb<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<T: Clone + 'static> Widget for Breadcrumb<T> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        match target {
            openapp_widget::AxActionTarget::Item(key) => {
                let expanded = self.popup_visible.peek();
                let ellipsis = openapp_widget::row_of_ax_key(&self.item_keys(), key)
                    .is_some_and(|(_, item)| item == BreadcrumbKey::Ellipsis);
                let table = openapp_widget::AxActionTable::default();
                let table = if ellipsis {
                    table.expansion(expanded, |action, _| match action {
                        openapp_a11y::AxExpandAction::Expand => {
                            self.popup_visible.set(true);
                        }
                        openapp_a11y::AxExpandAction::Collapse => {
                            self.popup_visible.set(false);
                        }
                    })
                } else {
                    table
                };
                if ellipsis && expanded {
                    table
                } else {
                    table.click(move |ctx| {
                        if let Some((visual, _)) =
                            openapp_widget::row_of_ax_key(&self.item_keys(), key)
                        {
                            self.activate_chip(ctx, visual);
                        }
                    })
                }
            }
            openapp_widget::AxActionTarget::Node
            | openapp_widget::AxActionTarget::PrimaryText
            | openapp_widget::AxActionTarget::InlineText(_)
            | openapp_widget::AxActionTarget::TextSurface(_) => {
                openapp_widget::AxActionTable::default()
            }
        }
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            if self.chip_geometry.is_reactive() {
                return;
            }
            let local = ctx
                .detached_frame()
                .expect("transient breadcrumb preparation requires a detached frame")
                .local();
            self.chip_geometry.set_detached(Rc::new(Self::derive_chips(
                local,
                ctx.theme.clone(),
                self.path.get(),
                BreadcrumbChipInputs {
                    label: &*self.label_fn,
                    icon: &*self.icon_fn,
                    declared_font: self.declared_font_size().map(|f| f.get()),
                    threshold: self.collapse_threshold,
                    custom_separator: matches!(self.separator, BreadcrumbSeparator::Custom(_)),
                },
            )));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let path = self.path.clone();
        let label = self.label_fn.clone();
        let icon = self.icon_fn.clone();
        let declared_font = self.declared_font_size().cloned();
        let threshold = self.collapse_threshold;
        let custom_separator = matches!(self.separator, BreadcrumbSeparator::Custom(_));
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.chip_geometry, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a: &Option<Rc<BreadcrumbGeometry<T>>>, b| match (a, b) {
                            (None, None) => true,
                            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                            _ => false,
                        },
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let style = inputs.style()?;
                            inputs.direction()?;
                            Some(Rc::new(Self::derive_chips(
                                Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
                                style,
                                path.get(),
                                BreadcrumbChipInputs {
                                    label: &*label,
                                    icon: &*icon,
                                    declared_font: declared_font.as_ref().map(|f| f.get()),
                                    threshold,
                                    custom_separator,
                                },
                            )))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity over the SAME pack and
    // states the bar paints with, for the runtime's layer. A pointer rung's
    // BACKGROUND is the hovered chip's; its OPACITY is the node's.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::breadcrumb_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    /// styleable-adoption family 4 — one `ListItem` per VISIBLE chip (the
    /// ellipsis included), framed by the same derived chip bands paint
    /// draws and the pointer hit-tests. Published under the breadcrumb's own
    /// node, so only while it publishes one (the opt-in `Navigation`
    /// landmark) — the per-segment gap the a11y matrix declared.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.accessibility()?;
        let geometry = self.chip_geometry.get()?;
        let frame = self.geometry_bounds.local()?;
        let keys = geometry.keys();
        let items = geometry
            .chips
            .iter()
            .filter_map(|chip| {
                let rect = self.geometry_bounds.to_local_rect(
                    self.geometry_bounds.to_committed_visual_rect(
                        self.geometry_bounds.visual(geometry.bounds, chip.rect),
                    ),
                );
                let mut node = crate::collection_a11y::item_node_full(
                    openapp_a11y::AxRole::ListItem,
                    Some(chip.label.clone()).filter(|n| !n.is_empty()),
                    false,
                    None,
                    None,
                );
                if chip.original.is_none() {
                    node.state.expanded = Some(self.popup_visible.get());
                }
                openapp_widget::ax_item(
                    &keys,
                    &BreadcrumbKey::of(chip.original),
                    node,
                    crate::collection_a11y::item_rect_local(frame, rect),
                )
            })
            .collect::<Vec<_>>();
        Some(openapp_widget::ax_items(&keys, items))
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled breadcrumb takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        // U4-2b: runtime clears active before release; consume the key it
        // resolves at this release point, preserving click-on-release semantics.
        if let UiEvent::MouseUp {
            button: MouseButton::Left,
            ..
        } = event
        {
            use openapp_widget::RowKeys as _;
            if let Some(visual) = self
                .items
                .peek()
                .hovered
                .and_then(|key| self.item_keys().position(&key))
            {
                self.cursor_chip.set_if_changed(visual);
                self.activate_chip(ctx, visual);
                return EventResult::Handled;
            }
        }
        // w3-19 (family 4) — the keyboard: the arrows move the cursor to the
        // chip on that side ON SCREEN (by the prepared chips' geometry, so a
        // mirrored RTL row follows), Home / End to the first / last chip, and
        // Space / Enter activate the cursor chip through the click's path.
        if let UiEvent::KeyDown { key, repeat, .. } = event {
            let count = self.chip_geometry.get().map_or(0, |g| g.chips.len());
            if count == 0 {
                return EventResult::Ignored;
            }
            let cursor = self.cursor_chip.peek().min(count - 1);
            if let Some(step) = crate::row_cursor::RowStep::for_axis_key(
                &ctx.direction().horizontal_key(key),
                openapp_geo::Orientation::Horizontal,
            ) {
                let navigation = crate::row_cursor::RowCursor::bind(
                    |_| Some(cursor),
                    |next| {
                        if let Some(index) = next {
                            self.cursor_chip.set_if_changed(index);
                        }
                    },
                    false,
                );
                navigation.step(&crate::row_cursor::IndexRows(count), step, 1, |_| true);
                return EventResult::Handled;
            }
            if matches!(key, Key::Space | Key::Enter) {
                if !*repeat {
                    self.activate_chip(ctx, cursor);
                }
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "Breadcrumb"
    }

    /// **Mechanism B.** The (collapsed-base) breadcrumb row's
    /// width is its natural segment-row width clamped to the available width;
    /// the height follows the resolved label and separator metrics. It is width-DEPENDENT and
    /// sources its first-class connected-tree size from a `width→Size` closure
    /// (the connected-tree size contract) reproducing `Size{ total_w.min(c.max.width),
    /// SEGMENT_HEIGHT }` — `None` (max-content) reports the un-clamped natural
    /// width. (The ellipsis popup is excluded.)
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let total_w = self.breadcrumb_natural_width(theme);
        let height = self.metrics(theme).1;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: total_w.min(width.unwrap_or(total_w)),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if self.popup_host.registered() {
            return;
        }
        let factory = self.popup_factory();
        let path = self.path.clone();
        let threshold = self.collapse_threshold;
        let eligible = MaybeSignal::computed(move || should_collapse(path.get().len(), threshold));
        let host = openapp_widget::PopupWhen::from_popup(self.popup_visible.clone(), move || {
            factory().expect("the live ellipsis guard is checked before building")
        })
        .within_read(eligible);
        self.popup_host.register(arena, host);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }

    /// **Register the [`openapp_widget::DropDecl`]
    /// handler so each segment is a drag-onto-folder drop target.**
    ///
    /// Breadcrumb is not `Clone`, so the typed + erased closures inline-mirror
    /// the [`openapp_widget::DropDecl`] body over cloned `Rc` cells (the house
    /// pattern — see `Tree::mount`). Both close over the same
    /// The same bound derived result serves erased and typed drop consumers.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.item_host(openapp_widget::ItemHost::new(
            &self.items,
            |view: &Self| {
                Rc::new(view.item_keys()) as Rc<dyn openapp_widget::RowKeys<BreadcrumbKey>>
            },
            |view: &Self, _| view.item_geometry(),
        ));

        let dropped = Rc::clone(&self.dropped);
        let resolve = {
            let geometry = self.chip_geometry.clone();
            let owner = self.geometry_bounds.clone();
            let path = self.path.clone();
            move |local: Point<Local>| -> Option<usize> {
                let index = geometry.get()?.segment(&owner, local)?;
                path.peek().get(index).map(|_| index)
            }
        };

        // DD-2 (§3.7): the typed handler receives the target-LOCAL drop pos;
        // mirror of `<Self as DropTarget<DragPayload>>::on_drop`.
        let on_drop_typed: Rc<dyn Fn(DragPayload, Point<Local>)> = {
            let resolve = resolve.clone();
            let dropped = Rc::clone(&dropped);
            // Hit geometry can precede a model write. Never dispatch a stale
            // segment value or an index outside the current path.
            let path = self.path.clone();
            Rc::new(move |payload: DragPayload, pos: Point<Local>| {
                if let Some(idx) = resolve(pos) {
                    if let Some(seg) = path.peek().get(idx) {
                        dropped.fire(SegmentDrop {
                            index: idx,
                            segment: seg.clone(),
                            payload: payload.clone(),
                        });
                    }
                }
            })
        };

        // Erased `can_accept` verdict — reproduces
        // `<Self as DropTarget<DragPayload>>::can_accept` exactly: accept only
        // a `DragPayload` that lands over a real (non-ellipsis) segment.
        let can_accept: Rc<dyn Fn(&DragPayload, Point<Local>) -> bool> = {
            let resolve = resolve.clone();
            Rc::new(move |_payload: &DragPayload, pos: Point<Local>| resolve(pos).is_some())
        };

        // Breadcrumb has no drag-hover highlight, so it declares no hover signal.
        mount.drop_target(
            openapp_widget::DropDecl::new(move |payload: DragPayload, pos| {
                on_drop_typed(payload, pos)
            })
            .resolve(move |payload, pos| {
                can_accept(payload, pos).then_some(openapp_widget::DropPlacement::Accept)
            }),
        );
    }

    /// **Accessibility node.** Published only when the app declared a role
    /// or a label through [`Accessible`](openapp_widget::Accessible); the node
    /// is an `AxRole::Navigation` landmark. Segments are not published as
    /// child nodes — they are rect-and-label records inside the derived chip
    /// geometry, not child widgets.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Navigation`
        // landmark when only a name was supplied. A plain breadcrumb with no
        // a11y builder still returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Navigation;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

/// Whether a path of length `len` collapses to the
/// `[first, …, parent, current]` ellipsis chrome under the given
/// `collapse_threshold`.
///
/// Collapse requires BOTH: (a) the path exceeds the threshold
/// (`len > threshold`), AND (b) the elided set `path[1 .. len-2]` is
/// NON-EMPTY (`len > 3`, i.e. `(len - 2) > 1`). Condition (b) closes the
/// smallest-collapse bug: with `threshold == 2` (the `.max(2)` clamp
/// floor) and `len == 3`, condition (a) fired (`3 > 2`) but the elided
/// range `path[1..1]` is empty — yielding a DEAD ellipsis chip whose
/// popup has zero items. When (b) is false the single middle segment
/// renders INLINE instead of behind a chip (we still honor the legit
/// `threshold == 2 / len == 4` collapse → a 1-item popup).
///
/// Pure function; consumed in lockstep by `breadcrumb_natural_width`,
/// `Renderable::paint`, and `build_ellipsis_popup` so the live measure,
/// the painted chrome, and the popup-presence decision never drift.
fn should_collapse(len: usize, collapse_threshold: usize) -> bool {
    len > collapse_threshold && len > 3
}

/// Intrinsic label width plus existing chip insets, with the stock minimum.
fn chip_width(theme: &openapp_style::ComputedStyle, label: &str, font_size: f32) -> f32 {
    let width = crate::typography::label_size(theme, label, font_size).width;
    openapp_geo::ContentInsets::new(openapp_style::defaults::breadcrumb_segment_padding(
        &theme.spacing,
    ))
    .expand(Size { width, height: 0.0 })
    .width
    .max(SEGMENT_HEIGHT)
}

impl<T: Clone + 'static> Breadcrumb<T> {
    /// Test-only: current owner-local physical bands and original path identities.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn chip_regions_for_test(&self) -> Vec<(Option<usize>, Rect<Local>)> {
        let Some(g) = self.chip_geometry.get() else {
            return Vec::new();
        };
        g.chips
            .iter()
            .map(|c| {
                (
                    c.original,
                    self.geometry_bounds.to_local_rect(
                        self.geometry_bounds.to_committed_visual_rect(
                            self.geometry_bounds.visual(g.bounds, c.rect),
                        ),
                    ),
                )
            })
            .collect()
    }
    /// Test-only: actual evaluations of the mounted geometry derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
    /// Test-only: shared output identity, for proving repeated reads reuse one bundle.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_identity_for_test(&self) -> Option<usize> {
        self.chip_geometry.get().map(|g| Rc::as_ptr(&g) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_worker::on_main;
    use std::cell::RefCell;

    fn bind_fixture_bands(
        bc: &Breadcrumb<String>,
        origin: Point<Committed>,
        bands: Vec<(Option<usize>, Rect<Local>)>,
    ) {
        let bounds = Signal::new(Some(Rect::new(origin.x, origin.y, 200.0, SEGMENT_HEIGHT)));
        let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
        let style = openapp_style::ComputedStyle::root_default();
        let _binding = openapp_widget::GeometryMount::bounds(&bc.geometry_bounds).bind(
            openapp_widget::GeometryBinding::detached(bounds.read_only(), direction.read_only()),
        );
        let path = bc.path.clone();
        bc.chip_geometry.bind(openapp_signals::derived_with_eq(
            |_: &Option<Rc<BreadcrumbGeometry<String>>>, _| false,
            move || {
                let committed = bounds.get()?;
                Some(Rc::new(BreadcrumbGeometry {
                    bounds: Rect::new(0.0, 0.0, committed.size.width, committed.size.height),
                    style: style.clone(),
                    path: path.get(),
                    font: SEGMENT_FONT_SIZE,
                    row_height: SEGMENT_HEIGHT,
                    separator_width: CHEVRON_WIDTH,
                    chips: bands
                        .iter()
                        .map(|(original, rect)| BreadcrumbChip {
                            original: *original,
                            rect: *rect,
                            label: String::new(),
                            icon: None,
                            separator: None,
                        })
                        .collect(),
                }))
            },
        ));
    }
    /// The fixture owns these exact bands; assertions below retain their old arithmetic.
    fn seed_three_chips(bc: &Breadcrumb<String>, origin: Point<Committed>) {
        bind_fixture_bands(
            bc,
            origin,
            vec![
                (Some(0), Rect::new(0.0, 0.0, 40.0, SEGMENT_HEIGHT)),
                (Some(1), Rect::new(44.0, 0.0, 40.0, SEGMENT_HEIGHT)),
                (Some(2), Rect::new(88.0, 0.0, 40.0, SEGMENT_HEIGHT)),
            ],
        );
    }

    #[test]
    fn segment_index_translates_local_pos_to_the_painted_chip() {
        on_main(|| {
            let path = Signal::new(vec!["a".to_string(), "b".to_string(), "c".to_string()]);
            let bc = Breadcrumb::new(path, |s: &String| s.clone());
            // Painted at window origin (10, 20).
            seed_three_chips(&bc, Point::new(10.0, 20.0));
            // Target-LOCAL (40, 5) → window (50, 25) → inside chip 1 ([54,94)? no:
            // chip 1 window x-range is [54, 94)). (35,5)→(45,25)→chip0 [10,50).
            assert_eq!(bc.segment_index_at_local(Point::new(35.0, 5.0)), Some(0));
            // Local (40,5) → window (50,25) → chip 1 starts at 54, so 50 is the
            // gap; local (48,5)→window(58,25)→chip1.
            assert_eq!(bc.segment_index_at_local(Point::new(48.0, 5.0)), Some(1));
            // Far right → no chip.
            assert_eq!(bc.segment_index_at_local(Point::new(400.0, 5.0)), None);
        });
    }

    #[test]
    #[cfg(test)]
    fn dispatch_segment_drop_fires_handler_with_index_segment_and_payload() {
        on_main(|| {
            let path = Signal::new(vec![
                "home".to_string(),
                "docs".to_string(),
                "proj".to_string(),
            ]);
            let seen: Rc<RefCell<Option<(usize, String, usize)>>> = Rc::new(RefCell::new(None));
            let seen_c = Rc::clone(&seen);
            let bc = Breadcrumb::new(path, |s: &String| s.clone());
            let _sub = bc.dropped().subscribe(move |d: &SegmentDrop<String>| {
                *seen_c.borrow_mut() = Some((d.index, d.segment.clone(), d.payload.paths.len()));
            });
            seed_three_chips(&bc, Point::new(0.0, 0.0));
            let payload = DragPayload::new(vec![
                std::path::PathBuf::from("/x"),
                std::path::PathBuf::from("/y"),
            ]);
            // Drop over the middle chip (window x-range [44, 84)); origin (0,0)
            // so local == window here.
            bc.dispatch_segment_drop(Point::new(60.0, 5.0), &payload);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*seen.borrow(), Some((1, "docs".to_string(), 2)));
        });
    }

    #[test]
    #[cfg(test)]
    fn dispatch_segment_drop_no_op_over_ellipsis_or_miss() {
        on_main(|| {
            let path = Signal::new(vec!["a".to_string()]);
            let fired = Rc::new(RefCell::new(false));
            let fired_c = Rc::clone(&fired);
            let bc = Breadcrumb::<String>::new(path, |s: &String| s.clone());
            let _sub = bc.dropped().subscribe(move |_d: &SegmentDrop<String>| {
                *fired_c.borrow_mut() = true;
            });
            // A single ellipsis chip (orig index None) at window origin.
            bind_fixture_bands(
                &bc,
                Point::new(0.0, 0.0),
                vec![(None, Rect::new(0.0, 0.0, ELLIPSIS_WIDTH, SEGMENT_HEIGHT))],
            );
            let payload = DragPayload::default();
            // Over the ellipsis chip → no dispatch (None orig index).
            bc.dispatch_segment_drop(Point::new(5.0, 5.0), &payload);
            // Outside every chip → no dispatch.
            bc.dispatch_segment_drop(Point::new(500.0, 5.0), &payload);
            assert!(!*fired.borrow());
        });
    }

    #[test]
    fn chip_width_minimum_is_segment_height() {
        // Empty label still produces at least a SEGMENT_HEIGHT-wide
        // chip (the minimum tap-target shape).
        let w = chip_width(
            &openapp_style::ComputedStyle::root_default(),
            "",
            SEGMENT_FONT_SIZE,
        );
        assert!(w >= SEGMENT_HEIGHT);
    }

    #[test]
    fn chip_width_scales_with_label_length() {
        let short = chip_width(
            &openapp_style::ComputedStyle::root_default(),
            "a",
            SEGMENT_FONT_SIZE,
        );
        let long = chip_width(
            &openapp_style::ComputedStyle::root_default(),
            "a much longer label string",
            SEGMENT_FONT_SIZE,
        );
        assert!(long > short);
    }
}
