//! **w5-79 — a just-opened modal's first frame is its settled frame.**
//!
//! A frame the runtime does not ask to redraw must already be the final one:
//! when `needs_redraw()` is `false`, a further tick without any input must
//! change ZERO pixels. Measured (w5-62, 2026-09-27): right after a modal
//! mounts, its card shadow is painted STALE (prepared before the card's fit
//! size is known) while `needs_redraw()` is `false` — so a live app keeps the
//! wrong shadow until the next input happens to repaint. Headless paints every
//! tick, which is why no existing pin saw it: this witness reads
//! `needs_redraw()` BEFORE the extra tick and then compares the frames.
//!
//! Measured by this witness at w5-62's base: ModalDialog / FormDialog /
//! AboutDialog change 41795 / 41803 / 41795 px on that idle tick; on the w5-62
//! tip 14519 / 19211 / 15515. RED until w5-79 (the modal lifecycle path,
//! w4-07's) lands.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    about_dialog, button, column, form_dialog, modal_dialog, text, FormError, FormField, FormFields,
};

/// A case's fixture builder.
type Build = fn() -> Box<dyn Widget>;

const WINDOW: Size = Size {
    width: 640.0,
    height: 480.0,
};

struct NoFields;

impl FormFields for NoFields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Mount `build` open; returns (the runtime asked for a redraw after the
/// mount's frames, pixels the next idle tick changes).
fn idle_tick_after_mount(name: &str, build: Build) -> (bool, usize) {
    let capture = std::env::var_os("OPENAPP_W579_OBSERVE_DIR").map(std::path::PathBuf::from);
    let mut trace = capture
        .as_ref()
        .map(|_| openapp_trace::TestSubscriber::install());
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let app =
        WidgetApp::new(move || WidgetApp::root(column().child(text("page")).child_boxed(build())));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    if let Some(root) = capture.as_deref() {
        if let Some(trace) = trace.as_mut() {
            write_observation(
                root,
                name,
                "construction-trace.json",
                &serde_json::to_vec_pretty(&trace_values(trace.subscriber_mut().drain()))
                    .expect("construction trace JSON"),
            );
        }
        for tick in 1..=3 {
            observed_tick(&mut h, root, name, tick, trace.as_mut().unwrap());
        }
    } else {
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let asked = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .needs_redraw();
    let before = h.framebuffer_rgba();
    if let Some(root) = capture.as_deref() {
        observed_tick(&mut h, root, name, 4, trace.as_mut().unwrap());
    } else {
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let after = h.framebuffer_rgba();
    let changed = before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    (asked, changed)
}

// SEAM-TEST-TAXONOMY: cell=D6 × L4; kind=frame-settle-invariant; mechanism=right after a modal (ModalDialog / FormDialog / AboutDialog) mounts, a frame the runtime does not ask to redraw is final — the next tick without input changes no pixel (a stale first-frame card shadow would stay on screen in a live app)
#[test]
fn a_just_opened_modal_paints_its_settled_frame() {
    crate::common::on_main(|| {
        let cases: [(&str, Build); 3] = [
            ("ModalDialog", || {
                Box::new(
                    modal_dialog(Signal::new(true), text("Delete this item?")).action(button("OK")),
                )
            }),
            ("FormDialog", || {
                Box::new(form_dialog(Signal::new(true), NoFields))
            }),
            ("AboutDialog", || Box::new(about_dialog(Signal::new(true)))),
        ];
        let mut failures = Vec::new();
        for (name, build) in cases {
            let (asked, changed) = idle_tick_after_mount(name, build);
            if !asked && changed != 0 {
                failures.push(format!(
                    "{name}: needs_redraw() is false after the mount, yet the next idle tick changes \
                     {changed} px — the first frame was not the settled one"
                ));
            }
        }
        assert!(failures.is_empty(), "[w5-79]\n{}", failures.join("\n"));
    });
}

// Opt-in observations only: identical builders, four original ticks, no flush,
// layout, warmup, mapping re-resolution, or cold-oracle call outside those ticks.
fn write_observation(root: &std::path::Path, name: &str, file: &str, data: &[u8]) {
    use std::io::Write;
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("w579 observation directory");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(file))
        .expect("preserve earlier w579 observations");
    file.write_all(data).expect("write w579 observation");
}
fn rect_bits<S>(rect: openapp_geo::space::Rect<S>) -> [u32; 4] {
    [
        rect.origin.x.to_bits(),
        rect.origin.y.to_bits(),
        rect.size.width.to_bits(),
        rect.size.height.to_bits(),
    ]
}
fn trace_values(records: Vec<openapp_trace::TraceRecord>) -> Vec<serde_json::Value> {
    records
        .into_iter()
        .enumerate()
        .map(|(sequence, record)| {
            serde_json::json!({
                "sequence": sequence, "name": record.name, "kind": format!("{:?}", record.kind),
                "id": format!("{:?}", record.id), "parent": format!("{:?}", record.parent),
                "origin_window": record.origin_window.raw(), "wall_time_ns": record.wall_time_ns,
                "duration_ns": record.duration_ns, "fields_debug": format!("{:?}", record.fields),
            })
        })
        .collect()
}
fn observed_tick(
    h: &mut HeadlessHarness<WidgetApp>,
    root: &std::path::Path,
    name: &str,
    tick: usize,
    trace: &mut openapp_trace::InstalledTestSubscriber,
) {
    let (_, geometry) = openapp_widget::geometry_discovery_probe::capture(
        openapp_widget::geometry_discovery_probe::Mode::Counts,
        || {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        },
    );
    let records = trace_values(trace.subscriber_mut().drain());
    let rgba = h.framebuffer_rgba();
    assert_eq!(rgba.len(), 640 * 480 * 4, "existing 1x fixture dimensions");
    let frame = h.last_frame().expect("the original tick produced a report");
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let mut bounds = runtime.bounds_snapshot_for_test();
    bounds.sort_by_key(|(id, _)| id.raw().get());
    let arena = runtime.arena();
    let nodes: Vec<_> = bounds
        .into_iter()
        .map(|(id, bounds)| {
            serde_json::json!({
                "id": id.raw().get(), "type": arena.get(id).map(|widget| widget.type_name()),
                "committed_rect_bits": rect_bits(bounds),
            })
        })
        .collect();
    let metadata = serde_json::json!({
        "fixture": "unmodified initially-open w579 builders", "case": name,
        "tick": tick, "frame_index": frame.frame_index,
        "width": 640, "height": 480, "format": "RGBA8888 Premul",
        "needs_redraw_after_tick": runtime.needs_redraw(),
        "full_clear": frame.full_clear, "harness_full_clear": h.last_frame_was_full_clear(),
        "damage_rect_bits": frame.damage.iter().copied().map(rect_bits).collect::<Vec<_>>(),
        "paint_ops": frame.paint_ops, "layout_solved": frame.layout_solved,
        "signal_writes": frame.signal_writes, "effects_run": frame.effects_run,
        "ax_builds": frame.ax_builds, "wake": format!("{:?}", frame.wake),
        "dialog_ids": runtime.dialog_stack_ids_for_test().iter().map(|id| id.raw().get()).collect::<Vec<_>>(),
        "geometry_work_debug": format!("{:?}", geometry.work),
        "committed_nodes": nodes, "trace": records,
        "draw_shadow_path_bounds": null, "draw_shadow_parameters": null,
        "overlay_split": null,
        "observation_limits": "Existing frame/trace/count APIs only. No shadow-op or overlay-split tee; do not infer these from static call order.",
    });
    write_observation(root, name, &format!("tick-{tick}.rgba"), &rgba);
    write_observation(
        root,
        name,
        &format!("tick-{tick}.json"),
        &serde_json::to_vec_pretty(&metadata).expect("w579 observation JSON"),
    );
}
