//! One lexical accepted native context for all related accessibility outputs.
use super::preedit_cache::PreeditPublication;
use super::*;

impl RichDocArea {
    pub(super) fn read_accessibility_snapshot(
        &self,
    ) -> openapp_widget::WidgetAccessibilitySnapshot {
        let handle = self.handle();
        let wrap = self
            .layout_bounds
            .get()
            .map_or(1.0, |bounds| handle.preedit_wrap_width(bounds.size.width));
        handle.with_preedit_publication(
            wrap,
            |publication| {
                let regional = self.freeze_region_text_surfaces(&publication);
                let grids = self.freeze_grids_for_publication(&publication);
                let mut text = if self.cell_edit_active() {
                    self.cell_edit_ax_text_for(&publication)
                } else {
                    match &publication {
                        PreeditPublication::Committed => self.body_ax_text_committed(),
                        _ => self.current_body_ax_text(&publication),
                    }
                };
                if self.session.region_edit_active() {
                    if let Some(text) = &mut text {
                        text.selection = None;
                    }
                }
                let headings = text
                    .as_ref()
                    .map_or_else(Vec::new, |text| self.text_heading_groups(text));
                let grids = grids.publish();
                let (items, source_order) = self.embed_accessibility();
                let value = text
                    .as_ref()
                    .map(|text| {
                        text.runs
                            .iter()
                            .map(|run| run.text.as_str())
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                {
                    let mut sync_snapshot = openapp_widget::WidgetAccessibilitySnapshot::default();
                    sync_snapshot.node = Some(
                        openapp_a11y::AccessibilityNode::new(
                            openapp_a11y::AxRole::MultilineTextField,
                        )
                        .with_name(None)
                        .with_value(Some(value))
                        .with_state({
                            let mut sync_init = openapp_a11y::AxState::default();
                            sync_init.read_only = self.edit_gate.is_read_only();
                            sync_init.disabled = !self.edit_gate.permits_input();
                            sync_init
                        }),
                    );
                    sync_snapshot.text = text;
                    sync_snapshot.headings = headings;
                    sync_snapshot.grids = grids;
                    sync_snapshot.items = items;
                    sync_snapshot.source_order = source_order;
                    sync_snapshot.surfaces =
                        regional.map(super::region_source::FrozenRegionSurfaces::publish);
                    sync_snapshot
                }
            },
            refuse_geometry,
        )
    }
}
fn refuse_text_geometry(content: &mut openapp_a11y::AxTextContent) {
    for run in &mut content.runs {
        run.bounds = None;
        run.character_positions = None;
        run.character_widths = None;
        run.version = None;
    }
}
fn refuse_geometry(snapshot: &mut openapp_widget::WidgetAccessibilitySnapshot) {
    if let Some(items) = &mut snapshot.items {
        for item in &mut items.items {
            item.rect = None;
        }
    }
    if let Some(text) = &mut snapshot.text {
        refuse_text_geometry(text);
    }
    for (_, grid) in &mut snapshot.grids {
        for row in &mut grid.rows {
            for cell in &mut row.cells.items {
                cell.rect = None;
            }
        }
    }
    if let Some(surfaces) = &mut snapshot.surfaces {
        for source in &mut surfaces.additional {
            source.rect = None;
            refuse_text_geometry(&mut source.content);
        }
    }
}
