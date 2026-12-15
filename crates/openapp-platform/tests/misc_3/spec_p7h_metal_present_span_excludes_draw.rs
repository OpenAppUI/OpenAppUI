//! P7 compositor migration of the legacy presentation contract.
//! Native scene/session and scheduling probes cover the corresponding hardware behavior.
#![allow(dead_code)]
const GPU: &str = include_str!("../../../openapp-paint/src/compositor/gpu.rs");
const APP: &str = include_str!("../../src/app.rs");

#[test]
fn compositor_present_span_excludes_ui_recording_and_raster() {
    let body = GPU.split("fn scene_inner(").nth(1).unwrap();
    let draw = body.find("draw(&mut recorder)").unwrap();
    let span = body.find("span_enter!(\"present::pass\")").unwrap();
    let submit = body.find("s.submit(encoder)").unwrap();
    let present = body.find("s.queue.present(output)").unwrap();
    let exit = body.rfind("span_exit!(present_span)").unwrap();
    assert!(GPU.contains("self.queue.submit([encoder.finish()])"));
    assert!(draw < span && span < submit && submit < present && present < exit);
}

/// RC review 2026-10-29 (D4): a failed diagnostic dump is reported and the
/// frame still presents; it never costs the frame (it used to return the
/// error, which demoted the window to software).
#[test]
fn diagnostic_dump_failure_never_costs_the_frame() {
    let body = GPU
        .split("if let Err(error) = scene.dump_if_requested(&s)")
        .nth(1)
        .unwrap();
    let logged = body.find("log::error!").unwrap();
    let present = body.find("s.queue.present(output)").unwrap();
    let exit = body.find("span_exit!(present_span)").unwrap();
    assert!(
        logged < present && present < exit,
        "the dump failure is logged, the frame presents, the present span closes after"
    );
    assert!(
        !body[..present].contains("return Err("),
        "no early return between a failed dump and the present"
    );
}
