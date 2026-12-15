//! Original block semantics through the existing aggregate AX publication.
use super::*;
impl RichDocArea {
    pub(super) fn embed_accessibility(
        &self,
    ) -> (
        Option<openapp_a11y::AxItemCollection>,
        Vec<openapp_widget::AxSourceChild>,
    ) {
        let sources = {
            let model = self.model.borrow_untracked();
            model
                .blocks()
                .enumerate()
                .map(|(index, block)| {
                    (
                        index,
                        block.id(),
                        block.as_embed().map(|embed| embed.payload().clone()),
                        block.as_table().is_some(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let total = sources.len();
        // The registry clone retains providers, not a borrow across callbacks.
        let registry = self.embeds.borrow().clone();
        let mut items = Vec::new();
        let mut order = Vec::new();
        let mut run = 0;
        let published = self.ax_published_runs.borrow().clone();
        for (index, id, payload, table) in sources {
            if let Some(payload) = payload {
                if let Some(node) = registry
                    .resolve(payload.as_ref())
                    .and_then(|renderer| renderer.accessibility(payload.as_ref()))
                {
                    let rect = self.embed_frame(index).and_then(|frame| {
                        self.layout_bounds.get().map(|bounds| {
                            [
                                frame.rect.origin.x - bounds.origin.x,
                                frame.rect.origin.y - bounds.origin.y,
                                frame.rect.size.width,
                                frame.rect.size.height,
                            ]
                        })
                    });
                    let key = openapp_widget::ax_key(&id);
                    order.push(openapp_widget::AxSourceChild::Item(key));
                    items.push(openapp_a11y::AxItem::new(key, index, node).with_rect(rect));
                }
            }
            if table {
                order.push(openapp_widget::AxSourceChild::Grid(openapp_widget::ax_key(
                    &id,
                )));
            }
            for _ in 0..published.get(index).map_or(0, Vec::len) {
                order.push(openapp_widget::AxSourceChild::TextRun(run));
                run += 1;
            }
        }
        if self.cell_edit_active() || items.is_empty() {
            order.clear();
        }
        (
            if items.is_empty() {
                None
            } else {
                Some(openapp_a11y::AxItemCollection::new(total, items))
            },
            order,
        )
    }
}
