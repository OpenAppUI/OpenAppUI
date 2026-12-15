//! A computed mapping does not void the geometry gate.
//!
//! A computed (`MappingValue::computed`) mapping reads plain values the signal
//! graph cannot see, so every publication re-reads it. That used to force the
//! WHOLE geometry preparation walk on every `prepare_geometry` call: any
//! window holding a `GroupBox` (or a clipped container, a menu, a tooltip)
//! next to an editor walked its tree several times per idle frame.
//!
//! Pinned here: with nothing changed, repeated preparations re-read the
//! computed mapping without walking; a change the mapping reads (the box's
//! bounds move its clip) still walks and republishes.
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{group_box, text_field};
use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D4 × L3; kind=behavioural; mechanism=a tree with a computed mapping and prepared editor geometry skips the preparation walk while steady and walks again once the mapping's input moves
#[test]
fn a_computed_mapping_does_not_force_the_walk() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            group_box("Box").body(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "abcdefghij".to_string(),
                )))
                .build(),
            )
        });
        let id = rt.insert_dyn_scoped(Box::new(widget)).0;
        rt.set_root(id);
        let size = Size {
            width: 500.0,
            height: 220.0,
        };
        rt.layout(size);
        SignalRuntime::flush();
        rt.prepare_geometry();
        rt.prepare_geometry();

        let walks = rt.geometry_walk_count_for_test();
        for _ in 0..5 {
            rt.prepare_geometry();
        }
        assert_eq!(
            rt.geometry_walk_count_for_test(),
            walks,
            "a steady tree with a computed mapping must not walk"
        );

        // The mapping's input moves: the next frame's preparation walks.
        rt.layout(Size {
            width: 420.0,
            height: 180.0,
        });
        rt.prepare_geometry();
        assert!(
            rt.geometry_walk_count_for_test() > walks,
            "a moved mapping input must re-prepare"
        );
        let settled = rt.geometry_walk_count_for_test();
        rt.prepare_geometry();
        assert_eq!(rt.geometry_walk_count_for_test(), settled);
    });
}
