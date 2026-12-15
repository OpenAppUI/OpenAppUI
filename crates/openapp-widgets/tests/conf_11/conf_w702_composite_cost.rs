//! Current w5-139/D-prime workloads, measured without a timing gate.
use crate::common::{on_main, MountSpec};
use crate::style_support::{new_fixture_support, roster::roster};
use openapp_geo::{Insets, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Sizable, Styled, WidgetApp};

#[test]
fn raster_overlay_workload_costs_are_measured_with_exact_idle_frames() {
    on_main(|| {
        let mut measurements = Vec::new();
        // The three workloads named by w5-149. These are workload selection,
        // not exemptions from any scene, placement or byte comparison.
        for name in ["DropdownBody", "ModalDialog", "FindBar"] {
            let case = roster()
                .into_iter()
                .find(|c| c.name == name)
                .expect("canonical workload exists");
            let build = case.build;
            let mut h: HeadlessHarness<WidgetApp> = crate::common::mount(
                MountSpec::new(Size {
                    width: 1280.0,
                    height: 800.0,
                })
                .scale_factor(2.0)
                .unpainted(),
                move || {
                    openapp_widgets::container()
                        .padding(Insets::uniform(32.0))
                        .body(
                            openapp_widgets::container()
                                .width(300.0)
                                .height(200.0)
                                .body(build()),
                        )
                },
            );
            h.tick();
            new_fixture_support::prepare(&mut h, case.fixture_contract, case.type_name)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            for _ in 0..5 {
                h.tick();
            }
            let expected = h.framebuffer_rgba();
            let mut samples = Vec::new();
            let mut ops = Vec::new();
            for _ in 0..30 {
                let start = std::time::Instant::now();
                h.tick();
                samples.push(start.elapsed().as_nanos());
                let count = h.last_frame().expect("actual frame report").paint_ops;
                assert!(
                    count > 0,
                    "{name}: empty idle skip cannot stand in for painted overlay"
                );
                ops.push(count);
                // Readback/comparison is deliberately outside timed tick.
                assert_eq!(
                    h.framebuffer_rgba(),
                    expected,
                    "{name}: repeated painted idle frames cannot accumulate pixels"
                );
            }
            samples.sort_unstable();
            measurements.push(serde_json::json!({"scene":name,"mode":"painted_idle_no_clock_advance","logical":[1280,800],"scale":2,"n":30,"mean_ns":samples.iter().sum::<u128>()/30,"p95_ns":samples[28],"max_ns":samples[29],"paint_ops":ops,"exact_idle_frames":30}));
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testkit-cluster-evidence/w702");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("overlay-workload-costs.json"),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
    });
}
