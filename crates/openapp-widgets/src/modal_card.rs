//! The panel a modal dialog paints over its scrim: the one place that decides where it is.
//!
//! A modal's own box is the whole window (its scrim). The panel is a rect inside that box, and
//! `ModalDialog`, `FormDialog`, `AboutDialog`, `alert` and `confirm` all take it from a
//! [`ModalCard`]: paint, child placement, the content clip and the outside-click boundary read
//! the same rect.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Local, Rect};
use openapp_geo::{Insets, Size, WidgetId};
use openapp_signals::{MaybeSignal, Signal};
use openapp_widget::{
    ChildClip, ChildSlot, LayoutStyle, MappingValue, SolvedChild, StructuralChildPlacement,
    SurfaceChrome, SurfaceStyle,
};

use crate::typography::LengthContext;

/// Where a modal's panel is. A clone shares the fitted size, which is how a dialog and the
/// `ModalDialog` it wraps stay on one rect.
#[derive(Clone)]
pub(crate) struct ModalCard {
    /// The size the app declared (`.width(..)`, `.max_height(..)`). It sizes the panel, never the
    /// dialog's own box, so no dialog exports it as its layout style.
    pub(crate) sizing: LayoutStyle,
    /// The size [`Self::fit`] resolved from the measured content. Child placement writes it before
    /// paint and the outside-click boundary read it in the same frame. `None` until the content
    /// has been measured once.
    fitted: Signal<Option<Size>>,
}

impl ModalCard {
    pub(crate) fn new() -> Self {
        Self {
            sizing: LayoutStyle::default(),
            fitted: Signal::new(None),
        }
    }

    fn place<S>(fitted: Option<Size>, sizing: &LayoutStyle, window: Rect<S>) -> Rect<S> {
        match fitted {
            Some(size) => Rect {
                origin: openapp_geo::space::Point::new(
                    window.origin.x + (window.size.width - size.width) * 0.5,
                    window.origin.y + (window.size.height - size.height) * 0.5,
                ),
                size,
            },
            None => openapp_widget::dialog_panel_rect(window, sizing),
        }
    }

    /// The panel centered in `window`: the fitted panel, or the declared / default one while the
    /// content is unmeasured.
    pub(crate) fn rect<S>(&self, window: Rect<S>) -> Rect<S> {
        Self::place(self.fitted.peek(), &self.sizing, window)
    }

    /// [`Self::rect`], subscribing the caller to the fitted size.
    pub(crate) fn tracked_rect<S>(&self, window: Rect<S>) -> Rect<S> {
        Self::place(self.fitted.get(), &self.sizing, window)
    }

    /// Fit the panel to `target` (the measured content plus its chrome) within the declared size
    /// and the window, and keep the result for every reader.
    pub(crate) fn fit<S>(&self, window: Rect<S>, target: Size) -> Rect<S> {
        let card = openapp_widget::dialog_fit_panel_rect(window, &self.sizing, target);
        self.fitted.set_if_changed(Some(card.size));
        card
    }

    /// The panel as a mapping surface: what the dialog paints and the outside-click boundary.
    pub(crate) fn surface(&self) -> MappingValue<Option<Rect<openapp_geo::space::Committed>>> {
        MappingValue::from(self.fitted.clone())
            .zip::<LayoutStyle>(self.sizing)
            .with_bounds(|(fitted, sizing), window| Some(Self::place(fitted, &sizing, window)))
    }

    /// The clip of a dialog that holds its content itself: the panel, or the content box when the
    /// panel is too small for its border and padding.
    ///
    /// Only that dialog declares it. A clip covers the whole child subtree, so on a wrapper
    /// (`AboutDialog`, `alert`, `confirm`) it would cut off the scrim and the shadow that the
    /// wrapped `ModalDialog` paints.
    pub(crate) fn clip(
        &self,
        style: &SurfaceChrome,
        padding: &Rc<Cell<f32>>,
        context: &LengthContext,
    ) -> MappingValue<Option<ChildClip>> {
        let border = style
            .style
            .border
            .clone()
            .unwrap_or_else(|| openapp_style::Border::NONE.into());
        self.surface()
            .zip::<openapp_style::Border>(border)
            .zip::<Insets>(padding_source(padding, &style.style, context))
            .with_bounds(|((card, border), padding), _| {
                card.map(|card| {
                    openapp_widget::box_overflow_clip(
                        card,
                        openapp_geo::BoxInsets::new(border.insets(), padding),
                    )
                    .unwrap_or_else(|| ChildClip::square(card))
                })
            })
    }
}

/// A dialog's content padding as a mapping input: the stamped `padding` unless the panel style
/// overrides it. Read on every evaluation.
pub(crate) fn padding_source(
    padding: &Rc<Cell<f32>>,
    style: &SurfaceStyle,
    context: &LengthContext,
) -> MaybeSignal<Insets> {
    let (padding, style, context) = (Rc::clone(padding), style.clone(), context.clone());
    MaybeSignal::computed(move || {
        style.resolve_padding(Insets::uniform(padding.get()), &context.cascade().spacing)
    })
}

/// The panel's content box: the panel inset by its border and `padding`.
pub(crate) fn content_rect<S>(
    card: Rect<S>,
    style: &SurfaceChrome,
    padding: f32,
    spacing: &openapp_style::SpacingScale,
) -> Rect<S> {
    style
        .box_insets(
            Insets::uniform(padding),
            openapp_style::Border::NONE,
            spacing,
        )
        .content_rect(card)
}

/// The size a child solved at in this frame's measure.
pub(crate) fn solved_size(children: &[SolvedChild], id: WidgetId) -> Option<Size> {
    children
        .iter()
        .find(|child| child.id == id)
        .map(|child| child.size)
}

/// The title at the top of a panel's content box, with the gap below it. Zero height when the
/// dialog has no title.
pub(crate) struct TitleBand {
    title: Option<WidgetId>,
    title_height: f32,
    /// The height the band takes from the content box.
    pub(crate) height: f32,
}

impl TitleBand {
    pub(crate) fn measure(header: &ChildSlot, solved: &[SolvedChild], gap: f32) -> Self {
        let title = header.child().map(|child| child.id());
        let title_height = title
            .and_then(|id| solved_size(solved, id))
            .map_or(0.0, |size| size.height);
        Self {
            title,
            title_height,
            height: if title.is_some() {
                title_height + gap
            } else {
                0.0
            },
        }
    }

    /// Place the title at the top of `inner` and return the rest of `inner` below the band.
    pub(crate) fn place(
        &self,
        inner: Rect<Local>,
        children: &mut Vec<StructuralChildPlacement>,
    ) -> Rect<Local> {
        if let Some(title) = self.title {
            children.push(StructuralChildPlacement::new(
                title,
                Rect::new(
                    inner.origin.x,
                    inner.origin.y,
                    inner.size.width,
                    self.title_height,
                ),
            ));
        }
        Rect::new(
            inner.origin.x,
            inner.origin.y + self.height,
            inner.size.width,
            (inner.size.height - self.height).max(0.0),
        )
    }
}
