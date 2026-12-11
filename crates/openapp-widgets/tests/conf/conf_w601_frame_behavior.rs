#[test]
fn unbound_event_localization_is_loud_in_debug_instead_of_origin_zero() {
    openapp_widgets_testkit::on_main(|| {
        let bounds = openapp_widget::GeometryBounds::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bounds.to_local(
                openapp_geo::space::Point::<openapp_geo::space::Committed>::new(9.0, 11.0),
            )
        }));
        if cfg!(debug_assertions) {
            assert!(
                result.is_err(),
                "unbound geometry silently accepted an event as local"
            );
        }
    });
}
