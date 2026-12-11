//! Mounted content-only replay of the existing accepted immutable page.
use super::*;

/// A production mounted view of one committed native page's content. It uses
/// the editor's accepted preparation and immutable painter, without a second
/// paginator, detached fixture, selection/caret/chrome or live model borrow in
/// renderer callbacks. Set its allocation with the ordinary sizing builders.
///
/// An edit repaints the stretch of the page it changed, not the page.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct RichDocPageContent {
    source: PageSource,
    page: MaybeSignal<usize>,
    sizing: openapp_widget::LayoutStyle,
    cached: RefCell<Option<(usize, u64, Rc<super::content::DocContentSnapshot>)>>,
    /// The paper's size, which is all the allocation depends on.
    paper: Option<ReadSignal<(u32, u32)>>,
    /// The size last painted into, for mapping the page onto the view.
    painted: Rc<Cell<Option<Size>>>,
    /// The mounted node's repaint door.
    repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    /// Follows the page's picture key, and nothing else of the document, so
    /// an edit on another page leaves this view clean; repaints what a
    /// change of the key changed. `None` for a frozen source.
    _watch: Option<openapp_signals::EffectHandle>,
}
/// Paper units added above and below a changed stretch: ink a little outside
/// its slice (a tall accent, a descender, an underline) is repainted with it.
const BAND_MARGIN: f32 = 24.0;
/// `(page, its content version, the document revision when the page has no
/// reusable version)`. Equal keys mean an identical picture; a page without
/// a version cannot be compared, so every revision counts as a change.
type PictureKey = (usize, Option<u64>, u64);
// One source per view, built once; boxing a variant would only add an indirection.
#[allow(clippy::large_enum_variant)]
enum PageSource {
    Live(RichDocAreaHandle),
    Frozen(MaybeSignal<Option<RichDocPdfSnapshot>>),
}
impl RichDocAreaHandle {
    /// Mount an actual content-only page view in a thumbnail rail or other
    /// native layout. Page changes are reactive. Out-of-range, continuous and
    /// unavailable preparation paint nothing and never reuse stale success.
    /// The view shows committed source, not transient editor composition.
    pub fn page_content(&self, page: impl Into<MaybeSignal<usize>>) -> RichDocPageContent {
        let page: MaybeSignal<usize> = page.into();
        let picture = {
            let (handle, page) = (self.clone(), page.clone());
            openapp_signals::derived_with_eq(
                |a: &PictureKey, b: &PictureKey| a == b,
                move || {
                    let page = page.get();
                    let _ = handle.version.get();
                    let revision = handle.model.revision_signal().get();
                    match handle.page_content_version(page) {
                        Some(version) => (page, Some(version), 0),
                        None => (page, None, revision),
                    }
                },
            )
        };
        let paper = {
            let (handle, page) = (self.clone(), page.clone());
            openapp_signals::derived_with_eq(
                |a: &(u32, u32), b: &(u32, u32)| a == b,
                move || {
                    let page = page.get();
                    let _ = handle.version.get();
                    let _ = handle.model.revision_signal().get();
                    live_paper_size(&handle, page)
                        .map_or((0, 0), |size| (size.width.to_bits(), size.height.to_bits()))
                },
            )
        };
        let painted = Rc::new(Cell::new(None::<Size>));
        let repaint = Rc::new(RefCell::new(None::<openapp_widget::RepaintHandle>));
        let watch = {
            let (handle, picture) = (self.clone(), picture.clone());
            let (painted, repaint) = (Rc::clone(&painted), Rc::clone(&repaint));
            let bands = RefCell::new(None::<super::query::PageContentBands>);
            openapp_signals::guarded_root_effect(move || {
                let (page, _, _) = picture.get();
                let now = handle
                    .model
                    .try_borrow_untracked()
                    .is_ok()
                    .then(|| handle.with_page_query(|core| core.page_content_bands(page)))
                    .flatten();
                let was = bands.replace(now.clone());
                let Some(target) = repaint.borrow().clone() else {
                    return;
                };
                let change = match (&was, &now) {
                    (Some(was), Some(now)) => was.changed(now),
                    (None, None) => super::query::PageChange::None,
                    _ => super::query::PageChange::Whole,
                };
                match (change, painted.get(), now) {
                    (super::query::PageChange::None, _, _) => {}
                    (super::query::PageChange::Band(top, bottom), Some(size), Some(now))
                        if now.page_height > 0.0 =>
                    {
                        // The page is drawn stretched over the whole view.
                        let scale = size.height / now.page_height;
                        let top = ((top - BAND_MARGIN) * scale).floor().max(0.0);
                        let bottom = ((bottom + BAND_MARGIN) * scale).ceil().min(size.height);
                        if bottom > top {
                            target.content(Rect::new(0.0, top, size.width, bottom - top));
                        }
                    }
                    _ => target.paint(),
                }
            })
        };
        RichDocPageContent {
            source: PageSource::Live(self.clone()),
            page,
            sizing: Default::default(),
            cached: RefCell::new(None),
            paper: Some(paper),
            painted,
            repaint,
            _watch: Some(watch),
        }
    }
}
/// The paper size of a live page: the prepared page's own, else the model's.
fn live_paper_size(handle: &RichDocAreaHandle, page: usize) -> Option<Size> {
    handle.model.try_borrow_untracked().ok()?;
    let prepared = handle
        .with_page_layout(|pages| {
            pages
                .pages()
                .get(page)
                .map(|page| page.page_setup().clone())
        })
        .flatten();
    let setup = prepared.or_else(|| {
        handle
            .model
            .try_borrow_untracked()
            .ok()
            .map(|model| model.page_setup())
    });
    Some(setup.map_or(
        Size {
            width: 0.0,
            height: 0.0,
        },
        |setup| Size {
            width: setup.page_width,
            height: setup.page_height,
        },
    ))
}
impl RichDocPageContent {
    pub(crate) fn frozen(
        source: MaybeSignal<Option<RichDocPdfSnapshot>>,
        page: MaybeSignal<usize>,
    ) -> Self {
        Self {
            source: PageSource::Frozen(source),
            page,
            sizing: Default::default(),
            cached: RefCell::new(None),
            paper: None,
            painted: Rc::new(Cell::new(None)),
            repaint: Rc::new(RefCell::new(None)),
            _watch: None,
        }
    }
    fn snapshot(&self) -> Option<Rc<super::content::DocContentSnapshot>> {
        let PageSource::Live(handle) = &self.source else {
            return None;
        };
        let page = self.page.get();
        // Painting does not follow the document: the watch does, and asks
        // for the stretch that changed.
        handle.model.try_borrow_untracked().ok()?;
        handle
            .with_page_query(|core| {
                let version = core.page_content_version(page);
                if let Some(version) = version {
                    if let Some((old_page, old_version, snapshot)) = self.cached.borrow().as_ref() {
                        if *old_page == page && *old_version == version {
                            return Some(Rc::clone(snapshot));
                        }
                    }
                }
                let snapshot = Rc::new(core.page_content_snapshot(page)?);
                *self.cached.borrow_mut() = version.map(|v| (page, v, Rc::clone(&snapshot)));
                Some(snapshot)
            })
            .or_else(|| {
                self.cached.borrow_mut().take();
                None
            })
    }
}
impl Renderable for RichDocPageContent {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        match &self.source {
            PageSource::Live(_) => {
                self.painted.set(Some(bounds.size));
                if let Some(snapshot) = self.snapshot() {
                    snapshot.paint_page(ctx, 0, bounds);
                }
            }
            PageSource::Frozen(source) => {
                if let Some(snapshot) = source.get() {
                    if let Some(size) = snapshot
                        .page_size_at(self.page.get())
                        .and_then(|size| openapp_geo::fit_intrinsic_size(size, bounds.size, false))
                    {
                        let paper = Rect::new(
                            bounds.origin.x + (bounds.size.width - size.width) / 2.,
                            bounds.origin.y + (bounds.size.height - size.height) / 2.,
                            size.width,
                            size.height,
                        );
                        ctx.painter.fill_rect(
                            paper,
                            // Printed paper is white under every theme.
                            &openapp_paint::Paint::Solid(
                                openapp_style::palette::NEUTRAL_SURFACE_WHITE,
                            ),
                        );
                        snapshot.paint_page(ctx, self.page.get(), paper);
                    }
                }
            }
        }
    }
}
impl openapp_widget::Sizable for RichDocPageContent {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for RichDocPageContent {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&openapp_style::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.repaint.borrow_mut() = Some(mount.repaint_handle());
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let page = self.page.get();
        let handle = match &self.source {
            PageSource::Frozen(source) => {
                let size = source
                    .get()
                    .and_then(|snapshot| snapshot.page_size_at(page))
                    .unwrap_or_default();
                return Some(openapp_widget::IntrinsicSize::new(size));
            }
            PageSource::Live(handle) => handle,
        };
        let _ = handle;
        // Only the paper's size: an edit that leaves it alone owes no layout.
        let (width, height) = self.paper.as_ref().map(|paper| paper.get())?;
        let size = Size {
            width: f32::from_bits(width),
            height: f32::from_bits(height),
        };
        Some(openapp_widget::IntrinsicSize::new(size))
    }
}
