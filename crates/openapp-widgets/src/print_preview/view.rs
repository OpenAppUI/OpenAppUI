//! Standard controls and a single canonical scene camera.
use super::setup::tr;
use super::*;
use crate::{Accessible, Column};
use openapp_geo::space::{Local, Rect};
use openapp_model::{ListModel, VecModel};
use openapp_signals::{EffectHandle, MaybeSignal};
use openapp_widget::{Renderable, Sizable, Styled, Widget};

fn command(handle: Preview, key: &str, action: impl Fn(&Preview) + 'static) -> crate::Button {
    let button = crate::button(tr(key)).variant(crate::ButtonVariant::Toolbar);
    button.clicked().listen(move |_| action(&handle));
    button
}
fn page_name(page: usize, count: usize) -> String {
    crate::bundled_i18n::tr!(
        "preview-page-status",
        page = (if count == 0 { 0 } else { page + 1 }) as u64,
        count = count as u64
    )
    .into_owned()
}
pub(super) fn build(handle: Preview) -> (Column, EffectHandle) {
    // The scene attaches to the preview's camera; `with_handle` swaps the
    // camera before mount and bumps the epoch, so the scene rebuilds around it.
    let scene = openapp_widget::dynamic(handle.state.camera_epoch.read_only(), (), {
        let handle = handle.clone();
        move |_, _| {
            let snapshot = handle.state.snapshot.clone();
            let page = handle.state.page.clone();
            let bounds = MaybeSignal::computed(move || {
                let size = snapshot
                    .get()
                    .and_then(|s| s.page_size_at(page.get()))
                    .unwrap_or_default();
                Rect::<Local>::new(0., 0., size.width, size.height)
            });
            let paper = crate::RichDocPageContent::frozen(
                handle.state.snapshot.read_only().into(),
                handle.state.page.read_only().into(),
            )
            .fill();
            openapp_scene::scene_view(paper, bounds).with_handle(&handle.view_handle())
        }
    })
    .fill();
    let keys = crate::container()
        .background(openapp_style::ColorRole::Background)
        .accessibility_label(crate::bundled_i18n::tr!("preview-page-canvas").into_owned())
        .keys(crate::KeyClaim::Only(vec![
            openapp_platform::Key::PageUp,
            openapp_platform::Key::PageDown,
            openapp_platform::Key::End,
        ]))
        .body(scene)
        .fill();
    let nav = handle.clone();
    keys.key_pressed().listen(move |e| {
        if e.modifiers != openapp_platform::Modifiers::NONE {
            return;
        }
        match e.key {
            openapp_platform::Key::PageUp => {
                nav.previous_page();
            }
            openapp_platform::Key::PageDown => {
                nav.next_page();
            }
            openapp_platform::Key::End => {
                nav.select_page(nav.page_count().saturating_sub(1));
            }
            _ => {}
        }
    });
    let status = handle.clone();
    let previous = handle.clone();
    let next = handle.clone();
    let navigation = crate::row()
        .child(
            command(handle.clone(), "preview-previous", |h| {
                h.previous_page();
            })
            .disabled(MaybeSignal::computed(move || {
                previous.page_count() == 0 || previous.state.page.get() == 0
            })),
        )
        .child(crate::text(MaybeSignal::computed(move || {
            page_name(status.state.page.get(), status.page_count())
        })))
        .child(
            command(handle.clone(), "preview-next", |h| {
                h.next_page();
            })
            .disabled(MaybeSignal::computed(move || {
                next.state.page.get().saturating_add(1) >= next.page_count()
            })),
        );
    let request = Signal::new(None::<i64>);
    let goto = crate::number_field(request.clone())
        .min(1)
        .step(1)
        .scroll_to_step(false)
        .placeholder(crate::bundled_i18n::tr!("preview-page-hint").into_owned())
        .accessibility_label(crate::bundled_i18n::tr!("preview-go-page").into_owned())
        .width(120.);
    let nav = handle.clone();
    goto.submitted().listen(move |v| {
        if let Some(v) = v
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|v| v.checked_sub(1))
        {
            nav.select_page(v);
        }
        request.set_if_changed(None);
    });
    let zoom = handle.clone();
    let zoom_label = crate::text(MaybeSignal::computed(move || {
        // The camera may be swapped before mount (`with_handle`).
        zoom.state.camera_epoch.get();
        let viewport = zoom.view_handle().viewport_signal().get();
        crate::bundled_i18n::tr!(
            "preview-zoom-status",
            percent = (viewport.zoom().get() * 100.).round() as u64
        )
        .into_owned()
    }))
    // A status reading, not a control: the bar never squeezes it under its
    // own text (a narrower bar moves whole items into the overflow menu).
    .flex_shrink(0.);
    let controls = crate::toolbar()
        .width(openapp_style::Dimension::Percent(1.))
        .child(goto)
        .child(command(handle.clone(), "preview-fit-page", |h| {
            h.fit_page();
        }))
        .child(command(handle.clone(), "preview-fit-width", |h| {
            h.fit_width();
        }))
        .child(command(handle.clone(), "preview-actual-size", |h| {
            h.actual_size();
        }))
        .child(command(handle.clone(), "editor-zoom-out", |h| {
            h.view_handle()
                .zoom_at(h.view_handle().viewport_center(), 0.8)
        }))
        .child(zoom_label)
        .child(command(handle.clone(), "editor-zoom-in", |h| {
            h.view_handle()
                .zoom_at(h.view_handle().viewport_center(), 1.25)
        }));
    let no_print = handle.clone();
    let no_export = handle.clone();
    let output = crate::row()
        .child(
            command(handle.clone(), "preview-export", |h| {
                // A failure is already shown in the view's status line.
                h.export_pdf().ok();
            })
            .variant(crate::ButtonVariant::Secondary)
            .disabled(MaybeSignal::computed(move || no_export.page_count() == 0)),
        )
        .child(
            command(handle.clone(), "preview-print", |h| {
                let _ = h.print();
            })
            .variant(crate::ButtonVariant::Primary)
            .disabled(MaybeSignal::computed(move || {
                no_print.is_printing() || no_print.page_count() == 0
            })),
        );
    // The existing VirtualList virtualizes thumbnail mounts. This projection owns
    // page numbers only, never another document/page preparation or renderer.
    let pages = Rc::new(VecModel::<usize>::from(
        (0..handle.page_count()).collect::<Vec<_>>(),
    ));
    let model = pages.clone();
    let source = handle.clone();
    let observe = openapp_signals::guarded_effect(move || {
        let count = source.page_count();
        let old = model.len();
        model.truncate(count);
        for page in old..count {
            model.push(page);
        }
    });
    let thumbs = handle.clone();
    let thumbnails = crate::virtual_list(pages, move |page, _| {
        let index = *page;
        let source = thumbs.clone();
        let label = MaybeSignal::computed(move || {
            let page = page_name(index, source.page_count());
            if source.state.page.get() == index {
                crate::bundled_i18n::tr!("preview-selected-page", page = page).into_owned()
            } else {
                page
            }
        });
        let preview = crate::RichDocPageContent::frozen(
            thumbs.state.snapshot.read_only().into(),
            index.into(),
        );
        // The same physical paper aspect ratio is contained in a bounded tile.
        let thumb = preview.width(180.).height(150.);
        let caption = thumbs.clone();
        let caption = MaybeSignal::computed(move || {
            let page = (index + 1) as u64;
            if caption.state.page.get() == index {
                crate::bundled_i18n::tr!("preview-current-thumbnail", page = page).into_owned()
            } else {
                crate::bundled_i18n::tr!("preview-thumbnail", page = page).into_owned()
            }
        });
        let tile = crate::container()
            .body(crate::column().child(thumb).child(crate::text(caption)))
            .accessibility_label(label)
            .height(210.);
        let selected = thumbs.clone();
        tile.clicked().listen(move |_| {
            selected.select_page(index);
        });
        tile
    })
    .row_height(210.)
    .fill()
    .width(180.)
    .min_height(0.)
    .accessibility_label(crate::bundled_i18n::tr!("preview-thumbnails").into_owned());
    let mut sidebar = crate::column().gap(8.).width(310.);
    if handle.state.document.borrow().is_some() {
        sidebar = sidebar.child(
            crate::disclosure_group(
                crate::bundled_i18n::tr!("preview-page-setup").into_owned(),
                Signal::new(false),
            )
            .body(setup::build(handle.clone())),
        );
    }
    let source = handle.clone();
    sidebar = sidebar.child(
        crate::disclosure_group(
            crate::bundled_i18n::tr!("preview-document-text").into_owned(),
            Signal::new(false),
        )
        .accessibility_label(crate::bundled_i18n::tr!("preview-source-text").into_owned())
        .body(
            crate::text(MaybeSignal::computed(move || {
                source
                    .snapshot()
                    .map_or_else(String::new, |s| s.source_text().to_owned())
            }))
            .selectable(true),
        ),
    );
    let details = handle.clone();
    let status = crate::text(MaybeSignal::computed(move || {
        if let Some(error) = details.state.error.get() {
            return error.to_string();
        }
        match details.state.job.get().map(|job| job.0.get()) {
            Some(PrintOutcome::Pending) => {
                crate::bundled_i18n::tr!("preview-print-pending").into_owned()
            }
            Some(PrintOutcome::Completed) => {
                crate::bundled_i18n::tr!("preview-print-completed").into_owned()
            }
            Some(PrintOutcome::Cancelled) => {
                crate::bundled_i18n::tr!("preview-print-cancelled").into_owned()
            }
            Some(PrintOutcome::Failed(e)) => crate::bundled_i18n::tr!(
                "preview-print-failed",
                reason = match e {
                    openapp_platform_services::PrintFailure::Backend(reason) => reason,
                    openapp_platform_services::PrintFailure::Unsupported =>
                        crate::bundled_i18n::tr!("preview-print-unsupported").into_owned(),
                    openapp_platform_services::PrintFailure::InvalidPdf =>
                        crate::bundled_i18n::tr!("preview-print-invalid-pdf").into_owned(),
                }
            )
            .into_owned(),
            None => String::new(),
        }
    }))
    .selectable(true);
    (
        crate::column()
            .fill()
            .padding(8.)
            .gap(4.)
            .child(navigation)
            .child(controls)
            .child(output)
            .child(
                crate::row()
                    .fill()
                    .min_height(0.)
                    .child(thumbnails)
                    .child(keys)
                    // The panel spans its viewport: the room it leaves the
                    // scrollbar is END padding, so it stands on the bar's
                    // side in either direction.
                    .child(
                        crate::scroll_area(crate::container().padding_end(10.).body(sidebar))
                            .fill()
                            .width(320.),
                    ),
            )
            .child(status),
        observe,
    )
}

impl Renderable for PrintPreview {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(ctx, bounds);
    }
}
impl Widget for PrintPreview {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        self.attach_handle();
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(ctx, bounds);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id);
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.body.disabled_source()
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Generic)
                .with_name(Some(crate::bundled_i18n::tr!("preview-title").into_owned()))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_live_region(Some(openapp_a11y::AxLiveRegion::Polite)),
                ),
        )
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        Widget::children(&self.body, out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.body.register_children(arena);
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(cascade)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
    fn type_name(&self) -> &'static str {
        "PrintPreview"
    }
}
impl Sizable for PrintPreview {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        self.body.sizing()
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        self.body.sizing_mut()
    }
}
impl Accessible for PrintPreview {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        self.body.ax_decl_mut()
    }
}
impl openapp_style::Styleable for PrintPreview {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        self.body.style_slots()
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        self.body.style_slots_mut()
    }
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        self.body.supports(target)
    }
}
