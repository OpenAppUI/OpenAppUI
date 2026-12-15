//! Calendar selection is a declared part, never an informal role-only path.
#![forbid(unsafe_code)]
#[test]
fn calendar_selection_declares_its_kind_and_public_override() {
    let source = include_str!("../../src/calendar_view.rs");
    assert!(
        source.contains("selected_day_style: openapp_widget::InkSurfaceStyle"),
        "CalendarView selected day has no declared ink-surface part"
    );
    assert!(
        source.contains("pub fn selected_day_style("),
        "CalendarView selected day has no override door"
    );
}
#[test]
fn calendar_selection_reads_declared_defaults_instead_of_direct_roles() {
    let source = include_str!("../../src/calendar_view.rs");
    assert!(
        source.contains("defaults::calendar_selected_fill()"),
        "CalendarView selection fill bypasses its declared default"
    );
    assert!(
        source.contains("defaults::calendar_selected_ink()"),
        "CalendarView selection ink bypasses its declared default"
    );
}
