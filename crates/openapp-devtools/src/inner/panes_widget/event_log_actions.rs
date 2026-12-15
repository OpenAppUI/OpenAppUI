//! Real framework controls for the event console. The query and selection are
//! signals shared with the pane; platform services own clipboard and save UI.
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_model::{ListModel, Selection};
use openapp_signals::Signal;
use openapp_widget::{
    PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    Widget, WidgetArena,
};
use openapp_widgets::{button, text_field_bound};

pub(super) const HEIGHT: f32 = 64.0;

pub(super) struct EventLogActions {
    pending: RefCell<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}

impl EventLogActions {
    pub(super) fn new<M: ListModel<Item = super::event_log::EventRow> + 'static>(
        query: Signal<String>,
        selection: Signal<Selection<super::event_log::EventRowKey>>,
        rows: Rc<M>,
    ) -> Self {
        let copy_label = Signal::new("Copy".to_string());
        let copy_result = copy_label.clone();
        let export_label = Signal::new("Export JSON".to_string());
        let export_result = export_label.clone();
        let clear_selection = selection.clone();
        let search = text_field_bound(query.clone())
            .placeholder("Find events (⌘F)")
            .build();
        let reset = button("Reset filter");
        reset.clicked().listen(move |_| query.set(String::new()));
        let clear = button("Clear");
        clear.clicked().listen(move |_| {
            clear_selection.update_if_changed(|s| s.clear());
            crate::inner::subscriber::clear_current_subscriber();
        });
        let copy = button(copy_label);
        let copy_rows = Rc::clone(&rows);
        let copy_selection = selection.clone();
        copy.clicked().listen(move |_| {
            // D-03 — every selected row, newest first, one per line.
            let selected = super::event_log::selected_rows(&*copy_rows, &copy_selection.peek());
            if selected.is_empty() {
                copy_result.set("Select a row".into());
            } else {
                copy_result.set(
                    if super::event_log::copy_text(&selected)
                        .is_some_and(|text| openapp_platform::Clipboard::set_text(&text).is_ok())
                    {
                        "Copied".into()
                    } else {
                        "Copy failed".into()
                    },
                );
            }
        });
        let export = button(export_label);
        export.clicked().listen(move |_| {
            // D-04 — one structured record per row; D-03 — the selected
            // rows, or
            // every shown row when nothing is selected.
            let lines = super::event_log::export_rows(&*rows, &selection.peek());
            let json = super::event_log::export_document(&lines);
            let export_result = export_result.clone();
            // The unarmed handle detaches: export outlives this click callback.
            let _ = openapp_async::spawn_local(async move {
                if let Some(path) = openapp_platform::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .default_name("devtools-events.json")
                    .save_file_async()
                    .await
                {
                    export_result.set(if std::fs::write(path, json).is_ok() {
                        "Saved".into()
                    } else {
                        "Save failed".into()
                    });
                }
            });
        });
        Self {
            pending: RefCell::new(vec![
                Box::new(search),
                Box::new(reset),
                Box::new(clear),
                Box::new(copy),
                Box::new(export),
            ]),
            ids: Vec::new(),
        }
    }
}

impl Renderable for EventLogActions {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EventLogActions {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EventLogActions"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in self.pending.get_mut().drain(..) {
            self.ids.push(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let w = (size.width - 8.0).max(0.0);
        let reset_w = w.min(82.0);
        let search_w = (w - reset_w - 4.0).max(0.0);
        let action_w = ((w - 8.0) / 3.0).max(0.0);
        let rects = [
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(4.0, 0.0, search_w, 28.0),
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                8.0 + search_w,
                0.0,
                reset_w,
                28.0,
            ),
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(4.0, 32.0, action_w, 28.0),
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                8.0 + action_w,
                32.0,
                action_w,
                28.0,
            ),
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                12.0 + 2.0 * action_w,
                32.0,
                action_w,
                28.0,
            ),
        ];
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(rects)
                .map(|(&id, rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}
