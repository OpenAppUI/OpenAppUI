//! In-window menu chrome. WidgetApp installs a factory of [`MenuBar::auto`]
//! into each Runtime; its scoped arena root paints through the normal overlay
//! subtree walk. Direct callers can mount [`MenuBar::new`] with a captured def.

use openapp_geo::space::{Committed, Rect};
use openapp_geo::{Alignment, Size};
use openapp_paint::{Paint, Painter};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform_services::MenuDef;
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Popup, Renderable, Widget, WidgetId};
use std::{cell::Cell, rc::Rc};

use crate::surface_fallback::solid_or_fallback;

/// A horizontal menu strip, mounted as owned window chrome by `with_menu_bar`.
/// [`Self::auto`] reads the receiving window's drawn definition; [`Self::new`]
/// captures a definition for explicit widget-tree mounting.
pub struct MenuBar {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Optional captured [`MenuDef`]. `Some` when constructed via
    /// [`MenuBar::new`] — the widget paints this def. `None` when
    /// constructed via [`MenuBar::auto`] — the paint body reads from
    /// the registry instead.
    def: Option<MenuDef>,
    window: Cell<Option<openapp_platform::WindowId>>,
    labels: Vec<(usize, WidgetId, Rc<BarEntry>)>,
    selected: Signal<Option<usize>>,
    underlines: Signal<bool>,
    alt_pending: Cell<bool>,
    keyboard: MenuBarKeyboard,
    cursor: crate::row_cursor::RowCursor<'static, usize>,
}

impl MenuBar {
    /// Construct a [`MenuBar`] from a captured [`MenuDef`].
    ///
    /// The widget paints `def` on every frame. Use [`MenuBar::auto`]
    /// instead for the production path that consumes
    /// `openapp::WidgetApp::with_menu_bar`-registered defs through
    /// the per-window registry.
    pub fn new(def: MenuDef) -> Self {
        Self::construct(Some(def))
    }

    fn construct(def: Option<MenuDef>) -> Self {
        let selected = Signal::new(None);
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: Default::default(),
            def,
            window: Cell::new(None),
            labels: Vec::new(),
            cursor: crate::row_cursor::RowCursor::from_signal(selected.clone(), true),
            selected,
            underlines: Signal::new(false),
            alt_pending: Cell::new(false),
            keyboard: MenuBarKeyboard::for_platform(openapp_geo::Platform::current()),
        }
    }

    /// Construct a registry-sourced menu strip for the receiving window.
    ///
    /// The runtime mounts one scoped arena root while the window has a drawn
    /// menu definition. Ordinary layout commits its geometry in the band set
    /// by `menu_bar_strip_height`; the normal overlay walk paints that root.
    /// The widget reads the current definition on each paint, including live
    /// labels. Clearing the registration retires the root at the next layout.
    /// Direct callers can also mount this widget in their own tree.
    pub fn auto() -> Self {
        Self::construct(None)
    }

    /// Wrap this [`MenuBar`] in a [`Popup<MenuBar>`].
    ///
    /// The returned Popup is configured with
    /// [`PopupAnchor::below()`](openapp_widget::PopupAnchor::below)
    /// (the canonical menu-bar anchor relative to the window's title
    /// area or a parent container). Callers attach the trigger widget
    /// id via [`Popup::anchor_target`] when integrating with a
    /// specific parent container.
    pub fn into_popup(self) -> Popup {
        Popup::new(self)
    }

    /// Read the captured [`MenuDef`] if this MenuBar was constructed
    /// via [`MenuBar::new`]; returns `None` for [`MenuBar::auto`]
    /// (which reads the registry per-paint instead).
    ///
    /// Test-support accessor.
    pub fn def(&self) -> Option<&MenuDef> {
        self.def.as_ref()
    }

    fn source(&self) -> BarSource {
        BarSource {
            captured: self.def.clone(),
            window: self.window.get(),
        }
    }
    fn choose_first(&self) {
        if let Some(def) = self.source().definition() {
            self.selected.set_if_changed(
                def.items
                    .iter()
                    .position(|item| item.is_enabled() && top_level_label(item).is_some()),
            );
        }
    }
    fn activate_title(&self, index: usize) {
        if let Some((_, _, entry)) = self
            .labels
            .iter()
            .find(|(position, _, _)| *position == index)
        {
            entry.activate(true);
        }
    }
    fn keyboard_event(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<Committed>,
    ) -> openapp_widget::EventResult {
        use openapp_platform::{Key, Modifiers};
        use openapp_widget::{EventResult, UiEvent};
        match event {
            UiEvent::MouseDown { .. } | UiEvent::FocusLost => {
                self.selected.set_if_changed(None);
                self.alt_pending.set(false);
                self.underlines.set_if_changed(false);
            }
            UiEvent::KeyDown {
                key: Key::Alt,
                modifiers,
                ..
            } if self.keyboard.alt_mnemonics() && !modifiers.accelerator_class() => {
                self.alt_pending.set(true);
                self.underlines.set_if_changed(true);
            }
            UiEvent::KeyUp { key: Key::Alt, .. } if self.alt_pending.replace(false) => {
                if self.selected.peek().is_some() {
                    self.selected.set(None);
                } else {
                    self.choose_first();
                }
                self.underlines
                    .set_if_changed(self.selected.peek().is_some());
                return EventResult::Handled;
            }
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } => {
                self.alt_pending.set(false);
                if !*repeat && self.keyboard.access_key(key, *modifiers) {
                    if self.selected.peek().is_some() {
                        self.selected.set(None);
                    } else {
                        self.choose_first();
                    }
                    self.underlines
                        .set_if_changed(self.selected.peek().is_some());
                    return EventResult::Handled;
                }
                if *key == Key::Escape && self.selected.peek().is_some() {
                    self.selected.set(None);
                    self.underlines.set_if_changed(false);
                    return EventResult::Handled;
                }
                if let Key::Character(character) = key {
                    let selected = self.selected.peek().is_some();
                    let mnemonic = (self.keyboard.alt_mnemonics() && modifiers.alt
                        || selected && !modifiers.alt)
                        && !modifiers.accelerator_class();
                    if mnemonic {
                        let character = character
                            .chars()
                            .next()
                            .and_then(|c| c.to_lowercase().next());
                        let target = self.source().definition().and_then(|def| {
                            def.items.iter().enumerate().find_map(|(index, item)| {
                                if !item.is_enabled() {
                                    return None;
                                }
                                let label = top_level_label(item)?;
                                let parsed = openapp_platform_services::mnemonic::parse(&label);
                                let mnemonic = parsed.mnemonic.map(|(c, _)| c).or_else(|| {
                                    parsed
                                        .text
                                        .chars()
                                        .next()
                                        .and_then(|c| c.to_lowercase().next())
                                });
                                (mnemonic == character).then_some(index)
                            })
                        });
                        if let Some(index) = target {
                            self.activate_title(index);
                            return EventResult::Handled;
                        }
                        if selected {
                            return EventResult::Handled;
                        }
                    }
                }
                if let Some(index) = self
                    .selected
                    .peek()
                    .filter(|_| *modifiers == Modifiers::NONE)
                {
                    if matches!(key, Key::ArrowDown | Key::Enter | Key::Space) {
                        self.activate_title(index);
                        return EventResult::Handled;
                    }
                    let logical = ctx.direction().horizontal_key(key);
                    if let Some(step) = crate::row_cursor::RowStep::for_axis_key(
                        &logical,
                        openapp_geo::Orientation::Horizontal,
                    ) && let Some(def) = self.source().definition()
                    {
                        let rows = crate::row_cursor::IndexRows(def.items.len());
                        self.cursor
                            .step(&rows, step, def.items.len().max(1), |row| {
                                def.items[row].is_enabled()
                                    && top_level_label(&def.items[row]).is_some()
                            });
                    }
                    return EventResult::Handled;
                }
            }
            UiEvent::TextInput { .. } if self.selected.peek().is_some() => {
                return EventResult::Handled
            }
            _ => {}
        }
        EventResult::Ignored
    }

    /// The bar's natural (hug) strip width — the leading inset plus each
    /// top-level label's advance, using the SAME `top_level_label` /
    /// `menu_bar_label_advance` helpers the strip painter uses (SSOT, so the
    /// measured extent matches the painted labels). Used ONLY as the unbounded
    /// / max-content fallback in `measure_context` / `layout`; a `MenuBar::auto`
    /// bar (whose `MenuDef` lives in the per-window registry, unreachable here)
    /// falls back to [`MENU_BAR_AUTOMODE_HUG_FALLBACK_W`]. The displacement
    /// contract does NOT depend on this value — the min-content width is 0
    /// regardless — and the canonical top-strip placement fills the offered
    /// width, never this hug.
    /// The declared style capped and floored at one strip of `strip` (the
    /// caller's own declared height still wins).
    fn strip_layout_style(&self, strip: f32) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        if style.height.is_none() {
            let strip = openapp_style::Dimension::Px(strip);
            if style.max_height.is_none() {
                style.max_height = Some(strip);
            }
            if style.min_height.is_none() {
                style.min_height = Some(strip);
            }
        }
        style
    }

    fn natural_hug_width(&self, theme: &openapp_style::ComputedStyle, font_size: f32) -> f32 {
        match self.def.as_ref() {
            Some(def) => {
                let mut w = strip_insets(theme).horizontal();
                for item in &def.items {
                    if let Some(label) = top_level_label(item) {
                        w += menu_bar_label_advance(
                            theme,
                            &openapp_platform_services::mnemonic::parse(&label).text,
                            font_size,
                        );
                    }
                }
                w
            }
            None => MENU_BAR_AUTOMODE_HUG_FALLBACK_W,
        }
    }
}

impl Renderable for MenuBar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // P4.8-fix1 — source the def. `MenuBar::new`-constructed bars
        // paint their captured def; `MenuBar::auto`-constructed bars
        // read the per-window registry every paint so
        // `WidgetApp::with_menu_bar`-registered defs flow through to
        // pixels. When the registry has no entry under `auto` mode,
        // the paint body returns without drawing — a future
        // `with_menu_bar` call will install the def and the next
        // frame renders it.
        let def_owned: Option<MenuDef> = self.def.clone().or_else(|| {
            openapp_platform_services::menu::registry::get_drawn_menu_bar(ctx.window_id())
        });
        let Some(_def) = def_owned.as_ref() else {
            return;
        };

        // **P4-theme-fix4 Sub-E.2 — pass the theme through to the strip
        // painter.** The shared helper reads the theme's `surface` role for
        // the backdrop and the cascaded `color` for the label text.
        let app_theme = ctx.app_theme_handle();
        paint_menu_bar_background(ctx.painter, &app_theme, bounds);
    }
}

impl openapp_widget::Sizable for MenuBar {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders: name the bar (it names itself from the
/// menu definition's label otherwise) or hide it.
impl openapp_widget::Accessible for MenuBar {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for MenuBar {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Row,
            0.0,
            openapp_widget::FloorAxes::Both,
            self.labels.iter().map(|(_, id, _)| *id),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// The bar's block extent is its OWN CHROME, so it declares it
    /// rather than accepting whatever box it is handed.
    ///
    /// A widget
    /// whose extent is its own chrome must state it, or a parent that fills
    /// (a window root, the no-theme fallback harness) hands it the whole
    /// window and the bar's backdrop covers it. `measure_context` below
    /// already says "one strip tall", but a measure is an OFFER — a fill
    /// parent overrides it. A `max_height` CAP cannot be overridden, and the
    /// matching `min_height` keeps the strip from collapsing the other way.
    ///
    /// A caller's own declared height still wins: the cap composes only on an
    /// axis the caller left alone.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.strip_layout_style(openapp_widget::menu_bar_strip_height(
            &ComputedStyle::root_default(),
        ))
    }

    /// The cap and floor at the strip height of the covering
    /// cascade (its band type × its density).
    fn layout_style_resolved(&self, cascade: &ComputedStyle) -> openapp_widget::LayoutStyle {
        self.strip_layout_style(openapp_widget::menu_bar_strip_height(cascade))
            .resolve_spacing(&cascade.spacing)
    }

    /// The connected-tree size SOURCE — a WIDTH-DEPENDENT measure (the
    /// `Text`/`Breadcrumb` Mechanism-B idiom): the bar is "as wide as you offer,
    /// one strip tall". Declaring it here (rather than leaking a raw
    /// `constraints.max.width` out of `Renderable::layout`) is what makes the
    /// bar hardened-by-construction: the reconciler measures MIN-CONTENT WIDTH
    /// as `measure(openapp_widget::MeasureInput { width: Some(0), height: None }).size == 0` (`shadow.rs` `MinContent → Some(0.0)`), so the
    /// strip can NEVER be frozen as a rigid min-content floor that displaces
    /// fixed flex siblings — in ANY placement, however the caller misuses it. A
    /// full-width offer (or cross-axis `Stretch` in a Column, the canonical
    /// top-strip placement) still fills the bar edge-to-edge; the natural-hug
    /// width is the unbounded / max-content fallback only.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        // GAPS G83 — the hug width is measured at the SAME resolved band face
        // the strip painter shapes at, so the measure and the paint cannot
        // disagree under a themed type size.
        let hug_w = self.natural_hug_width(theme, crate::menu_chrome::menu_band_font_size(theme));
        let height = openapp_widget::menu_bar_strip_height(theme);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: match width {
                        Some(w) if w.is_finite() => w,
                        _ => hug_w,
                    },
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn type_name(&self) -> &'static str {
        "MenuBar"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.labels.iter().map(|(_, id, _)| *id));
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.labels.is_empty() {
            return;
        }
        self.window.set(
            arena
                .owning_window_raw()
                .and_then(std::num::NonZeroU64::new)
                .map(openapp_platform::WindowId::from_raw),
        );
        let source = self.source();
        let Some(def) = source.definition() else {
            return;
        };
        for (index, item) in def.items.iter().enumerate() {
            if top_level_label(item).is_none() {
                continue;
            }
            let entry = Rc::new(BarEntry {
                source: source.clone(),
                index,
                open: Signal::new(false),
                keyboard: Signal::new(false),
                selected: self.selected.clone(),
                underlines: self.underlines.clone(),
                mnemonics: self.keyboard.alt_mnemonics(),
            });
            let id = arena
                .insert_dyn(Box::new(MenuBarLabel::new(Rc::clone(&entry))))
                .0;
            self.labels.push((index, id, entry));
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.labels.retain(|(_, child, _)| *child != id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        theme: &ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let def = self.source().definition()?;
        let bands = menu_bar_label_bands(
            theme,
            Rect::new(0.0, 0.0, own.width, own.height),
            &def,
            direction,
        );
        let children = bands
            .into_iter()
            .filter_map(|(index, rect)| {
                let (_, id, _) = self
                    .labels
                    .iter()
                    .find(|(position, _, _)| *position == index)?;
                Some(openapp_widget::StructuralChildPlacement::new(*id, rect))
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(children))
    }
    fn handle(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<Committed>,
    ) -> openapp_widget::EventResult {
        self.keyboard_event(ctx, event)
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Menu)
                .with_name(self.source().definition().map(|def| def.label.get())),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for MenuBar {
    fn is_menu_bar_group(&self) -> bool {
        true
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Shared strip paint for the mounted recipient and its operation-parity witness.
// ─────────────────────────────────────────────────────────────────────────

/// Paint the menu-bar strip — backdrop + bottom border + horizontal
/// labels — at the given rect using the given def.
///
/// Used by the mounted MenuBar paint body and its operation-parity witness.
///
/// **P4-theme-fix4 Sub-E.2 theme adoption.** The backdrop reads the
/// `app_theme`'s `surface` role; the label text reads the cascade-resolved
/// `theme.color`; for a transparent value each falls back to a role (the
/// mode's surface pole, `on_background`). The bottom separator is
/// `defaults::rule`.
/// Committed and local title bands share one placement formula. This runs
/// without a painter; layout, input, AX and painting therefore agree before ink.
fn menu_bar_label_bands<S>(
    theme: &ComputedStyle,
    strip: Rect<S>,
    def: &MenuDef,
    direction: openapp_geo::LayoutDirection,
) -> Vec<(usize, Rect<S>)> {
    let mut leading = openapp_style::defaults::menu_bar_leading_inset(&theme.spacing);
    let font_size = crate::menu_chrome::menu_band_font_size(theme);
    def.items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let label = top_level_label(item)?;
            let label = openapp_platform_services::mnemonic::parse(&label).text;
            let width = menu_bar_label_advance(theme, &label, font_size);
            let x = if direction == openapp_geo::LayoutDirection::Ltr {
                leading
            } else {
                strip.size.width - leading - width
            };
            let rect = Rect::new(
                strip.origin.x + x,
                strip.origin.y,
                width,
                strip
                    .size
                    .height
                    .min(openapp_widget::menu_bar_strip_height(theme)),
            );
            leading += width;
            Some((index, rect))
        })
        .collect()
}
#[derive(Default)]
struct BarPaintState {
    underlines: bool,
}

fn paint_menu_bar_background(painter: &mut dyn Painter, app_theme: &Theme, strip: Rect<Committed>) {
    let backdrop = solid_or_fallback(
        &crate::surface_fallback::surface_paint(app_theme),
        crate::surface_fallback::surface_floor(app_theme),
    );
    painter.fill_rect(strip, &Paint::Solid(backdrop));
    let border = strip.split_edge(openapp_geo::RectEdge::Bottom, 1.0, 0.0).0;
    painter.fill_rect(
        border,
        &Paint::Solid(openapp_style::defaults::rule(app_theme)),
    );
}

fn paint_menu_bar_title(
    painter: &mut dyn Painter,
    theme: &ComputedStyle,
    app_theme: &Theme,
    band: Rect<Committed>,
    item: &openapp_platform_services::MenuItem,
    direction: openapp_geo::LayoutDirection,
    state: BarPaintState,
) {
    let Some(label) = top_level_label(item) else {
        return;
    };
    let label_color =
        crate::surface_fallback::ink_or_on_background(theme.ink(app_theme), app_theme);
    let parsed = openapp_platform_services::mnemonic::parse(&label);
    let label = parsed.text;
    let para = crate::typography::paragraph(
        theme,
        direction,
        &label,
        crate::menu_chrome::menu_band_font_size(theme),
        label_color,
    );
    let origin = para.origin_in(
        band,
        TextBox::CapBand,
        crate::mirror::align(direction, Alignment::CenterLeft),
    );
    painter.draw_paragraph(&para, origin);
    if state.underlines {
        let marker = parsed
            .mnemonic
            .or_else(|| label.chars().next().map(|c| (c, 0)));
        if let Some((_, byte)) = marker {
            let end = byte + label[byte..].chars().next().map_or(0, char::len_utf8);
            let a = para.caret_rect(openapp_text::BytePos(byte));
            let b = para.caret_rect(openapp_text::BytePos(end));
            painter.fill_rect(
                Rect::new(
                    origin.x + a.origin.x,
                    origin.y + a.origin.y + a.size.height - 1.0,
                    (b.origin.x - a.origin.x).abs().max(1.0),
                    1.0,
                ),
                &Paint::Solid(label_color),
            );
        }
    }
}

/// The leading inset before the first top-level label (shared by the strip
/// painter and the natural-width measure — SSOT) — the stock pack over the
/// cascade's spacing ramp.
fn strip_insets(theme: &ComputedStyle) -> openapp_geo::ContentInsets {
    openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: openapp_style::defaults::menu_bar_leading_inset(&theme.spacing),
        ..openapp_geo::Insets::ZERO
    })
}

/// The unbounded / max-content strip width used by `MenuBar::natural_hug_width`
/// ONLY when the bar was built via [`MenuBar::auto`] (its `MenuDef` is read
/// per-paint from the per-window registry, which `measure_context` cannot
/// reach). Inert for the displacement contract — the min-content width is 0
/// regardless — and never seen in the canonical top-strip placement, where the
/// bar fills the offered width.
const MENU_BAR_AUTOMODE_HUG_FALLBACK_W: f32 = 200.0;

/// The rendered label of a TOP-LEVEL menu item, or `None` for a separator /
/// no-op variant. The single source of truth for which items paint a label AND
/// which items contribute width (`menu_bar_label_advance`), so the painted
/// strip and its measured extent cannot diverge.
fn top_level_label(item: &openapp_platform_services::MenuItem) -> Option<String> {
    // w5-159: the live label, read where the strip paints / measures — the
    // row's own answer (api-h2 lane E2): a submenu's label, a (dynamic)
    // submenu's title, an action / disabled label, a top-level Predefined
    // role's framework word (rare shape; roles normally live inside
    // File/Edit/Window submenus), a top-level Command's registered title (or
    // the ⟨id⟩ diagnostic when unresolved). A separator has none.
    item.label()
}

/// Per-label horizontal advance — a proportional per-char estimate, not the
/// shaped `Paragraph::width()`. Shared
/// by the strip painter and the natural-width measure (SSOT), so the painted
/// strip and its measured extent cannot diverge.
///
/// **the estimate scales with the resolved type size.** The retired
/// form was a flat `8px/char`, welded to the equally-retired `14.0` face; a
/// themed face would have moved the glyphs without moving the columns. Written
/// multiply-BEFORE-divide so the default `14.0` face reproduces the historic
/// `8.0` per char EXACTLY (`14 × 8 = 112`, `112 / 14 = 8`, both exact in
/// `f32`). The trailing `+ 24.0` inter-title gutter is chrome, not type, and
/// stays fixed.
fn menu_bar_label_advance(
    theme: &openapp_style::ComputedStyle,
    label: &str,
    font_size: f32,
) -> f32 {
    ((label.chars().count() as f32) * ((font_size * 8.0) / 14.0))
        .max(crate::typography::label_size(theme, label, font_size).width)
        + 24.0
}

// Mounted title recipients share the menu's definition, not paint-produced hits.
#[derive(Clone)]
struct BarSource {
    captured: Option<MenuDef>,
    window: Option<openapp_platform::WindowId>,
}
impl BarSource {
    fn definition(&self) -> Option<MenuDef> {
        self.captured.clone().or_else(|| {
            self.window
                .and_then(openapp_platform_services::menu::registry::get_drawn_menu_bar)
        })
    }
}
struct BarEntry {
    source: BarSource,
    index: usize,
    open: Signal<bool>,
    keyboard: Signal<bool>,
    selected: Signal<Option<usize>>,
    underlines: Signal<bool>,
    mnemonics: bool,
}
impl BarEntry {
    fn item(&self) -> Option<openapp_platform_services::MenuItem> {
        self.source.definition()?.items.get(self.index).cloned()
    }
    fn enabled(&self) -> bool {
        self.item().is_some_and(|item| item.is_enabled())
    }
    fn submenu(&self) -> bool {
        self.item().is_some_and(|item| item.is_submenu())
    }
    fn activate(&self, keyboard: bool) {
        let Some(item) = self.item().filter(|item| item.is_enabled()) else {
            return;
        };
        self.selected.set_if_changed(None);
        self.keyboard.set_if_changed(keyboard);
        self.underlines.set_if_changed(keyboard && self.submenu());
        if self.submenu() {
            self.open.set_if_changed(true);
        } else {
            item.activate();
        }
    }
}
struct MenuBarLabel {
    sizing: openapp_widget::LayoutStyle,
    entry: Rc<BarEntry>,
    geometry: openapp_widget::GeometryBounds,
    popup_host: crate::owner_popup::OwnerPopup,
    disabled: openapp_widget::MaybeSignal<bool>,
    effects: openapp_widget::SurfacePaintState,
}
impl MenuBarLabel {
    fn new(entry: Rc<BarEntry>) -> Self {
        let enabled = Rc::clone(&entry);
        Self {
            sizing: Default::default(),
            entry,
            geometry: Default::default(),
            popup_host: Default::default(),
            effects: Default::default(),
            disabled: openapp_widget::MaybeSignal::computed(move || !enabled.enabled()),
        }
    }
    fn size(&self, theme: &ComputedStyle) -> Size {
        let label = self
            .entry
            .item()
            .as_ref()
            .and_then(top_level_label)
            .unwrap_or_default();
        Size {
            width: menu_bar_label_advance(
                theme,
                &openapp_platform_services::mnemonic::parse(&label).text,
                crate::menu_chrome::menu_band_font_size(theme),
            ),
            height: openapp_widget::menu_bar_strip_height(theme),
        }
    }
}
impl Renderable for MenuBarLabel {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let Some(item) = self.entry.item() else {
            return;
        };
        let selected = self.entry.selected.get() == Some(self.entry.index) || self.entry.open.get();
        if selected {
            let slots = openapp_style::StyleSlots::default().with_base(
                openapp_style::Style::default()
                    .with_background(openapp_style::palette::non_theme::NEUTRAL_TRANSPARENT)
                    .with_wash(openapp_style::defaults::wash(
                        ctx.app_theme(),
                        openapp_style::GroundRole::Surface,
                        openapp_style::defaults::WashState::Pressed,
                    )),
            );
            let resolved = openapp_style::resolve_style_slots(
                &ctx.theme,
                &openapp_style::StyleSlots::default(),
                &slots,
                openapp_style::AccessibilityPreferences::default(),
                openapp_style::PseudoStates::default(),
            );
            let mut surface = openapp_widget::ResolvedSurface::of(&resolved, ctx.app_theme());
            surface.border = openapp_style::ResolvedBorder::NONE;
            surface.shadow = openapp_paint::Shadow::NONE;
            openapp_widget::paint_resolved_surface(ctx, bounds, 0.0, &surface);
        }
        let state = BarPaintState {
            underlines: self.entry.mnemonics && self.entry.underlines.get(),
        };
        let app_theme = ctx.app_theme_handle();
        paint_menu_bar_title(
            ctx.painter,
            &ctx.theme,
            &app_theme,
            bounds,
            &item,
            ctx.direction,
            state,
        );
        let (ring, armed) = crate::pseudo_state_paint::default_focus_ring(
            crate::pseudo_state_paint::PseudoStateRead::read(ctx),
            ctx.app_theme(),
        );
        self.effects.paint_outline(ctx, bounds, 0.0, ring, armed);
    }
}
impl openapp_widget::Sizable for MenuBarLabel {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for MenuBarLabel {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "MenuBarLabel"
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry))
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.effects
            .prepare_outline(crate::pseudo_state_paint::stock_ring_armed_reach(
                ctx.app_theme,
            ));
    }
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }
    fn anchor_reach(&self) -> openapp_geo::Insets {
        self.effects.armed_reach()
    }
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.disabled.clone())
    }
    fn state_opacity(&self, theme: &Theme, state: openapp_widget::PseudoStateRead) -> Option<f32> {
        state.disabled().then(|| theme.derived_disabled_opacity())
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if self.popup_host.registered() {
            return;
        }
        let entry = Rc::clone(&self.entry);
        let open = entry.open.clone();
        self.popup_host.register(
            arena,
            openapp_widget::PopupWhen::from_popup(open, move || {
                let items = entry
                    .item()
                    .and_then(|item| item.submenu_items())
                    .unwrap_or_default();
                let body = crate::Menu::new(items).with_activation_dismiss(entry.open.clone());
                let body = if entry.keyboard.peek() {
                    body.with_first_row_highlighted()
                } else {
                    body
                };
                Popup::new(body)
                    .anchor(openapp_widget::PopupAnchor::below())
                    .dismiss_on_escape(true)
                    .dismiss_on_outside_click(true)
                    .reset_on_dismiss(entry.underlines.clone(), false)
            }),
        );
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let size = self.size(theme);
        Some(Box::new(move |_| openapp_widget::Measured::new(size)))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }
    fn handle(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<Committed>,
    ) -> openapp_widget::EventResult {
        use openapp_widget::{EventResult, UiEvent};
        if !self.entry.enabled() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::FocusGained => {
                self.entry.selected.set_if_changed(Some(self.entry.index));
                EventResult::Ignored
            }
            UiEvent::FocusLost
                if !self.entry.open.peek()
                    && self.entry.selected.peek() == Some(self.entry.index) =>
            {
                self.entry.selected.set_if_changed(None);
                EventResult::Ignored
            }
            UiEvent::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                ..
            } if self.geometry.peek().is_some_and(|rect| rect.contains(*pos)) => {
                self.entry.activate(false);
                EventResult::Handled
            }
            UiEvent::MouseMove { .. } if ctx.menu_bar_slide_armed() && !self.entry.open.peek() => {
                self.entry.activate(false);
                EventResult::Ignored
            }
            UiEvent::KeyDown {
                key:
                    openapp_platform::Key::Enter
                    | openapp_platform::Key::Space
                    | openapp_platform::Key::ArrowDown,
                repeat: false,
                ..
            } => {
                self.entry.activate(true);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let label = self.entry.item().as_ref().and_then(top_level_label)?;
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::MenuItem)
                .with_name(Some(
                    openapp_platform_services::mnemonic::parse(&label).text,
                ))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_disabled(!self.entry.enabled())
                        .with_selected(
                            self.entry.selected.get() == Some(self.entry.index)
                                || self.entry.open.get(),
                        )
                        .with_expanded(self.entry.submenu().then(|| self.entry.open.get())),
                ),
        )
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let table = openapp_widget::AxActionTable::default();
        if target != openapp_widget::AxActionTarget::Node || !self.entry.enabled() {
            return table;
        }
        if self.entry.submenu() {
            let expanded = self.entry.open.peek();
            let table = table.expansion(expanded, |action, _| match action {
                openapp_a11y::AxExpandAction::Expand => self.entry.activate(false),
                openapp_a11y::AxExpandAction::Collapse => {
                    self.entry.open.set(false);
                }
            });
            if !expanded {
                table.click(|_| self.entry.activate(false))
            } else {
                table
            }
        } else {
            table.click(|_| self.entry.activate(false))
        }
    }
}

impl openapp_widget::__private::WidgetProbes for MenuBarLabel {
    fn is_menu_bar_trigger(&self) -> bool {
        self.entry.submenu()
    }
    fn opens_popup_on_press(&self) -> bool {
        self.entry.submenu()
    }
}

/// The host convention is data; pointer routing never branches on it.
#[derive(Clone, Copy)]
enum MenuBarKeyboard {
    ControlF2,
    AltF10,
}
impl MenuBarKeyboard {
    fn for_platform(platform: openapp_geo::Platform) -> Self {
        if platform == openapp_geo::Platform::MacOs {
            Self::ControlF2
        } else {
            Self::AltF10
        }
    }
    fn alt_mnemonics(self) -> bool {
        matches!(self, Self::AltF10)
    }
    fn access_key(
        self,
        key: &openapp_platform::Key,
        modifiers: openapp_platform::Modifiers,
    ) -> bool {
        use openapp_platform::{Key, Modifiers};
        match self {
            Self::ControlF2 => *key == Key::F2 && modifiers == Modifiers::CTRL,
            Self::AltF10 => *key == Key::F10 && modifiers == Modifiers::NONE,
        }
    }
}
#[cfg(test)]
mod host_menu_keys {
    use super::*;
    use openapp_platform::{Key, Modifiers};
    #[test]
    fn native_conventions_preserve_option_text_and_altgr_on_every_host() {
        for platform in [
            openapp_geo::Platform::MacOs,
            openapp_geo::Platform::Windows,
            openapp_geo::Platform::Linux,
        ] {
            let keyboard = MenuBarKeyboard::for_platform(platform);
            let mac = platform == openapp_geo::Platform::MacOs;
            assert_eq!(keyboard.access_key(&Key::F2, Modifiers::CTRL), mac);
            assert_eq!(keyboard.access_key(&Key::F10, Modifiers::NONE), !mac);
            assert_eq!(keyboard.alt_mnemonics(), !mac);
            assert!(!keyboard.access_key(&Key::Character("f".into()), Modifiers::ALT));
            assert!(!keyboard.access_key(
                &Key::Character("f".into()),
                Modifiers::CTRL | Modifiers::ALT
            ));
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::space::Point;
    use openapp_paint::test_support::MockPainter;
    use openapp_platform::WindowId;
    use openapp_platform_services::menu::registry;
    use openapp_platform_services::MenuItem;
    use openapp_style::ComputedStyle;
    use openapp_widget::WidgetArena;

    #[test]
    #[cfg(feature = "__test-support")]
    fn real_menu_widget_preserves_committed_strip_operations_at_nonzero_origin() {
        openapp_widgets_testkit::on_main(|| {
            use openapp_paint::test_support::mock::PaintCall;
            for dark in [false, true] {
                for direction in [
                    openapp_geo::LayoutDirection::Ltr,
                    openapp_geo::LayoutDirection::Rtl,
                ] {
                    let def = MenuDef::new(
                        "App",
                        vec![
                            MenuItem::submenu(MenuDef::new("File", vec![])),
                            MenuItem::item(
                                "Open",
                                None,
                                "u41a.fixture.open",
                                openapp_signals::Event::new(),
                            ),
                        ],
                    );
                    let theme = if dark { Theme::dark() } else { Theme::light() };
                    let style = ComputedStyle::from_theme(&theme);
                    let committed = Rect::<Committed>::new(
                        17.0,
                        9.0,
                        340.0,
                        openapp_widget::menu_bar_strip_height(&style),
                    );
                    let mut expected = MockPainter::new();
                    paint_reference_strip(
                        &mut expected,
                        &style,
                        &theme,
                        committed,
                        &def,
                        direction,
                    );
                    let actual = paint_into_mock(MenuBar::new(def), committed, theme, direction);
                    let content = |calls: &[PaintCall]| {
                        calls
                            .iter()
                            .filter(|call| {
                                matches!(
                                    call,
                                    PaintCall::FillRect { .. } | PaintCall::DrawParagraph { .. }
                                )
                            })
                            .map(|call| format!("{call:?}"))
                            .collect::<Vec<_>>()
                    };
                    assert!(
                        !actual.paragraph_records.is_empty(),
                        "real mounted title labels must paint"
                    );
                    // Runtime save/clip brackets surround these operations; compare
                    // every emitted content operation and full paragraph record.
                    assert_eq!(content(&actual.calls), content(&expected.calls));
                    assert_eq!(
                        format!("{:?}", actual.paragraph_records),
                        format!("{:?}", expected.paragraph_records)
                    );
                }
            }
        });
    }

    /// Full-strip bounds for the inline paint witnesses (mirrors the
    /// runtime's 28px-tall menu-bar overlay strip across a 400px-wide
    /// window).
    const STRIP_BOUNDS: Rect<Committed> = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 400.0,
            height: 28.0,
        },
    };

    /// Primitive-operation oracle, never a widget walk.
    fn paint_reference_strip(
        painter: &mut dyn Painter,
        theme: &ComputedStyle,
        app_theme: &Theme,
        strip: Rect<Committed>,
        def: &MenuDef,
        direction: openapp_geo::LayoutDirection,
    ) {
        paint_menu_bar_background(painter, app_theme, strip);
        for (index, band) in menu_bar_label_bands(theme, strip, def, direction) {
            paint_menu_bar_title(
                painter,
                theme,
                app_theme,
                band,
                &def.items[index],
                direction,
                BarPaintState::default(),
            );
        }
    }

    /// Real mounted subtree at a declared nonzero allocation. No fabricated ID,
    /// stand-alone PaintCtx or detached child walk.
    fn paint_into_mock(
        bar: MenuBar,
        bounds: Rect<Committed>,
        theme: Theme,
        direction: openapp_geo::LayoutDirection,
    ) -> MockPainter {
        struct Positioned {
            child: openapp_widget::ChildSlot,
            size: Size,
            origin: openapp_geo::Point,
        }
        impl Renderable for Positioned {
            fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
        }
        impl Widget for Positioned {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn children(&self, out: &mut Vec<WidgetId>) {
                out.extend(self.child.id());
            }
            fn register_children(&mut self, arena: &mut WidgetArena) {
                self.child.realize(arena);
            }
            fn forget_child(&mut self, id: WidgetId) {
                self.child.forget(id);
            }
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::structural(
                    openapp_widget::OwnSize::Auto,
                    Vec::new(),
                ))
            }
            fn structural_placement(
                &self,
                _: openapp_geo::LayoutDirection,
                _: &ComputedStyle,
                _: Size,
                _: &[openapp_widget::SolvedChild],
            ) -> Option<openapp_widget::StructuralPlacement> {
                Some(openapp_widget::StructuralPlacement::new(vec![
                    openapp_widget::StructuralChildPlacement::new(
                        self.child.id()?,
                        Rect::new(
                            self.origin.x,
                            self.origin.y,
                            self.size.width,
                            self.size.height,
                        ),
                    ),
                ]))
            }
        }
        registry::clear_menu_bar(WindowId::MAIN);
        let mut app = openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(Positioned {
                child: openapp_widget::ChildSlot::new(bar),
                size: bounds.size,
                origin: openapp_geo::Point::new(bounds.origin.x, bounds.origin.y),
            })
        })
        .theme(Signal::new(theme));
        app.set_layout_direction(WindowId::MAIN, direction);
        let rt = app.runtime_mut(WindowId::MAIN).unwrap();
        rt.flush_signals();
        rt.layout(Size {
            width: 400.0,
            height: 80.0,
        });
        let mut painter = MockPainter::new();
        rt.paint(&mut painter);
        painter
    }

    /// A DARK app whose `surface` token is fully transparent,
    /// painted under a cascade whose ink an ancestor made transparent, gets
    /// the dark fallback pair — the mode's surface pole (black) under the
    /// `on_background` role (white) — and the separator is THE rule ink. The
    /// retired `FALLBACK_MENU_BAR_*` pair painted #ECECEC / #222222 here
    /// whatever the mode.
    #[test]
    fn a_dark_app_with_no_surface_and_no_ink_falls_back_to_roles() {
        use openapp_paint::test_support::mock::PaintCall;
        let def = MenuDef::new("App", vec![MenuItem::submenu(MenuDef::new("File", vec![]))]);
        let mut app_theme = Theme::dark();
        app_theme.surface = app_theme.surface.with_alpha(0);
        let cascade = openapp_style::cascade(
            &ComputedStyle::root_default(),
            &openapp_style::Style::default().with_color(openapp_style::ThemeColor::TRANSPARENT),
        );
        assert_eq!(
            cascade.ink(&app_theme).a(),
            0,
            "setup: the cascaded ink is transparent"
        );
        let mut painter = MockPainter::new();
        paint_reference_strip(
            &mut painter,
            &cascade,
            &app_theme,
            STRIP_BOUNDS,
            &def,
            openapp_geo::LayoutDirection::Ltr,
        );
        let fills: Vec<(Rect<Committed>, openapp_paint::Color)> = painter
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect { rect, paint } => {
                    paint.solid_color().map(|color| (*rect, color))
                }
                _ => None,
            })
            .collect();
        let floor = openapp_style::defaults::surface_pole(&app_theme);
        assert!(
            fills.iter().any(|(r, c)| *r == STRIP_BOUNDS && *c == floor),
            "the strip is floored at the dark surface pole: {fills:?}"
        );
        assert!(
            fills
                .iter()
                .any(|(_, c)| *c == openapp_style::defaults::rule(&app_theme)),
            "the bottom separator is `defaults::rule`: {fills:?}"
        );
        let inks: Vec<u32> = painter
            .paragraph_records
            .iter()
            .filter_map(|r| r.cache_key.as_ref())
            .map(|k| k.paragraph_inputs_for_test().3)
            .collect();
        let white = app_theme.on_background;
        let want = ((white.r() as u32) << 24)
            | ((white.g() as u32) << 16)
            | ((white.b() as u32) << 8)
            | white.a() as u32;
        assert!(
            !inks.is_empty() && inks.iter().all(|i| *i == want),
            "every label is inked `on_background`: {inks:08X?}"
        );
    }

    /// Count the label paragraphs (`draw_paragraph` calls) a paint pass
    /// recorded — one per rendered top-level menu label.
    fn label_paragraph_count(painter: &MockPainter) -> usize {
        painter.paragraph_calls().count()
    }

    // SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=painted-witness; mechanism=MenuBar::new paints its captured def's top-level labels at paint time (the def is the SOURCE of rendered output, not just a stored field)
    #[test]
    fn menu_bar_new_stores_def() {
        openapp_widgets_testkit::on_main(|| {
            let def = MenuDef::new(
                "App",
                vec![
                    MenuItem::submenu(MenuDef::new("File", vec![])),
                    MenuItem::submenu(MenuDef::new("Edit", vec![])),
                ],
            );
            let bar = MenuBar::new(def);

            // Secondary construction pin — the def is stored.
            let d = bar.def().expect("MenuBar::new must store the def");
            assert_eq!(d.label.peek(), "App");
            assert_eq!(d.items.len(), 2);

            // Primary witness — paint the bar and assert the captured def's
            // TWO top-level labels actually reach the painter as paragraphs.
            // This catches a perturbation where `MenuBar::paint` stops
            // consulting `self.def` (e.g. early-returns or reads the
            // registry instead): the stored field would still satisfy
            // `def()`, but no label paragraph would be drawn.
            let painter = paint_into_mock(
                bar,
                STRIP_BOUNDS,
                Theme::light(),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(
                label_paragraph_count(&painter),
                2,
                "MenuBar::new must paint one label paragraph per top-level \
             item from its captured def (the def is the SOURCE of \
             rendered labels, not merely a stored field)"
            );
            // The backdrop strip fill is also recorded — witnessing the
            // paint body ran the strip painter against the def.
            assert!(
                painter.calls.iter().any(|c| c.fill_paint().is_some()),
                "MenuBar::new paint must fill the strip backdrop"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=P4.8-fix1 × L8; kind=painted-witness; mechanism=MenuBar::auto reads the per-window registry EACH paint — a registration mid-run surfaces on the next paint; an empty registry paints no labels
    #[test]
    fn menu_bar_auto_has_no_captured_def() {
        openapp_widgets_testkit::on_main(|| {
            registry::clear_menu_bar(WindowId::MAIN);
            assert!(MenuBar::auto().def().is_none(), "auto never captures a def");
            let mut app = openapp_widget::WidgetApp::new_once(|| {
                openapp_widget::WidgetApp::root(crate::spacer())
            })
            .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(
                openapp_widget::MenuBarFactory::new(|_, _| Box::new(MenuBar::auto())),
            ));
            let frame = |app: &mut openapp_widget::WidgetApp| {
                let mut painter = MockPainter::new();
                app.runtime_mut(WindowId::MAIN).unwrap().tick(
                    &[],
                    Size {
                        width: 400.0,
                        height: 80.0,
                    },
                    &mut painter,
                );
                painter
            };
            assert_eq!(
                label_paragraph_count(&frame(&mut app)),
                0,
                "empty registration has no labels"
            );
            registry::register_menu_bar(
                WindowId::MAIN,
                MenuDef::new(
                    "Edit",
                    vec![
                        MenuItem::submenu(MenuDef::new("Find", vec![])),
                        MenuItem::submenu(MenuDef::new("Replace", vec![])),
                    ],
                ),
            );
            assert_eq!(
                label_paragraph_count(&frame(&mut app)),
                2,
                "registration reaches the next mounted frame"
            );
            let ids = app
                .runtime(WindowId::MAIN)
                .unwrap()
                .find(openapp_platform::query::Query::type_name("MenuBar"));
            registry::register_menu_bar(
                WindowId::MAIN,
                MenuDef::new(
                    "Edit",
                    vec![
                        MenuItem::submenu(MenuDef::new("Undo", vec![])),
                        MenuItem::submenu(MenuDef::new("Redo", vec![])),
                    ],
                ),
            );
            let updated = frame(&mut app);
            assert_eq!(label_paragraph_count(&updated), 2);
            assert_eq!(
                app.runtime(WindowId::MAIN)
                    .unwrap()
                    .find(openapp_platform::query::Query::type_name("MenuBar")),
                ids,
                "the same mounted auto root reads replacements"
            );
            let labels: Vec<_> = updated
                .paragraph_records
                .iter()
                .filter_map(|record| record.cache_key.as_ref())
                .map(|key| key.paragraph_inputs_for_test().0.to_owned())
                .collect();
            assert_eq!(
                labels,
                vec!["Undo", "Redo"],
                "replacement cannot retain captured old text"
            );
            registry::clear_menu_bar(WindowId::MAIN);
            assert_eq!(
                label_paragraph_count(&frame(&mut app)),
                0,
                "clear removes rendered labels"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L1; kind=mechanism-witness; mechanism=MenuBar::into_popup wraps MenuBar in Popup<W> per D4 BINDING — Popup::new construction at the call site
    #[test]
    fn menu_bar_into_popup_returns_popup_wrapper() {
        let def = MenuDef::new("App", vec![]);
        let bar = MenuBar::new(def);
        let popup: Popup = bar.into_popup();
        // D4 witness — the popup's content is a MenuBar. phase7.3-popup-arena-
        // migration collapsed `Popup<W>` → `Popup`; the constructed-but-not-yet-
        // mounted popup still holds its content as a pending value box, so the
        // typed downcast accessor proves the wrapped type.
        let _: &MenuBar = popup
            .content_as::<MenuBar>()
            .expect("into_popup wraps the MenuBar as popup content");
    }
}
