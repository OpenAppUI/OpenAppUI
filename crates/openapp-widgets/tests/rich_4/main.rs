//! Native rich-document contracts, split from rich_3 to retain the family line cap.
#[allow(unused_imports)]
pub use openapp_widgets_testkit as common;

mod cowriter_stored_api_roundtrips;
mod rich_doc_area_sizing_shipgate;

#[cfg(feature = "pdf")]
mod cowriter_equation_vector_export;

mod cowriter_empty_defaults;

mod cowriter_review_checkpoints;

mod cowriter_review_queue;

mod cowriter_table_styles;

mod cowriter_table_style_adoption;

mod cowriter_border_segments;

mod cowriter_border_segment_structure;

mod cowriter_border_segment_matrix;

mod cowriter_border_segment_controls;

#[cfg(feature = "pdf")]
mod cowriter_border_segment_export;

mod cowriter_input_commands;

mod cowriter_g172_g179;

// Chart heat lane D: a chart is a document embed (seeded renderer, insert_chart, undo / redo).
mod chart_rda_embed_round_trip;

// Chart heat lane D: PDF export paints a chart (and seeds the renderer under an empty registry).
#[cfg(feature = "pdf")]
mod chart_pdf_export_paints;

// Print preview handle made before the preview (handle-first, stable signals).
#[cfg(feature = "pdf")]
mod behav_print_preview_handle_first;
// A failed pdf_bytes is published like a failed export.
mod behav_print_preview_reports;
