//! Complete evidence for the frame the caller actually captured. Never ticks.
use openapp_platform::{headless::HeadlessHarness, App};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// Directory and content hashes of a completed, checked dump.
#[derive(Debug)]
pub struct Dump {
    pub directory: PathBuf,
    pub hashes: BTreeMap<String, String>,
}
/// The one lower directory policy, also used by raw platform diagnostics.
pub use openapp_env::dump_dir;
/// Hash actual artifact bytes, rather than decoded pixels or filenames.
pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// Dump pixels, annotations, published layout/AX and explicit trace availability.
/// No painted frame (`frame_index() == 0`) or missing publication is an error.
/// A frame report a self-inspecting DevTools bridge already drained is reported
/// as unavailable, like an absent trace observation. Trace capture must be installed before
/// the scene runs; the convenience spelling reports its absence honestly.
pub fn dump<A: App>(h: &mut HeadlessHarness<A>, tag: &str) -> Result<Dump, String> {
    dump_with_traces(h, &dump_dir(tag), None)
}
/// Complete dump with an optional already-installed subscriber observation.
/// The subscriber is not installed here: that would miss the captured frame.
pub fn dump_with_traces<A: App>(
    h: &mut HeadlessHarness<A>,
    directory: &Path,
    traces: Option<&openapp_trace::TestSubscriber>,
) -> Result<Dump, String> {
    let window = h.window_id();
    let frame_index = h.frame_index();
    let now = h.now();
    if frame_index == 0 {
        return Err(format!("window {window:?}: no captured frame"));
    }
    let bounds = h
        .app()
        .bounds_snapshot(window)
        .ok_or_else(|| format!("window {window:?}: layout publication unavailable"))?;
    let hits = h
        .app()
        .ax_hits(window)
        .ok_or_else(|| format!("window {window:?}: AX publication unavailable"))?;
    if bounds.is_empty() {
        return Err(format!("window {window:?}: empty layout publication"));
    }
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let annotations = h.annotations();
    let frame = h.snapshot();
    let annotated = frame.annotate(&annotations);
    let write_png = |name: &str, pixels: &[u8]| {
        openapp_paint::test_support::golden::write_png(
            &directory.join(name),
            frame.width(),
            frame.height(),
            pixels,
        )
        .map_err(|e| e.to_string())
    };
    write_png("frame.png", frame.rgba())?;
    write_png("frame.annotated.png", annotated.rgba())?;
    let mut layout = String::new();
    for (id, rect) in &bounds {
        layout.push_str(&format!(
            "{id:?}\t{}\t{rect:?}\n",
            h.app()
                .widget_type_name(window, *id)
                .unwrap_or("<unavailable>")
        ));
    }
    let ax = if hits.is_empty() {
        "AX publication available: no nodes\n".to_owned()
    } else {
        hits.iter().map(|hit| format!("{hit:?}\n")).collect()
    };
    let trace = traces.map_or_else(
        || "UNAVAILABLE: no preinstalled trace observation supplied\n".to_owned(),
        |subscriber| {
            let records = subscriber.records();
            format!("AVAILABLE: {} records\n{records:#?}\n", records.len())
        },
    );
    for (name, text) in [
        ("layout.txt", layout),
        ("ax.txt", ax),
        ("traces.txt", trace),
        (
            "report.txt",
            h.last_frame().map_or_else(
                || {
                    "UNAVAILABLE: frame report drained by a self-inspecting DevTools bridge\n"
                        .to_owned()
                },
                |r| format!("{r:#?}\n"),
            ),
        ),
    ] {
        std::fs::write(directory.join(name), text).map_err(|e| e.to_string())?;
    }
    let mut hashes = BTreeMap::new();
    for name in [
        "frame.png",
        "frame.annotated.png",
        "layout.txt",
        "ax.txt",
        "traces.txt",
        "report.txt",
    ] {
        let bytes = std::fs::read(directory.join(name)).map_err(|e| e.to_string())?;
        if bytes.is_empty() {
            return Err(format!("{name}: empty evidence"));
        }
        hashes.insert(name.to_owned(), hash(&bytes));
    }
    let source = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .map_err(|e| e.to_string())?;
    if !source.status.success() {
        return Err("source revision unavailable".into());
    }
    let manifest = serde_json::json!({"window":window.raw().get(),"frame_index":frame_index,"clock":format!("{now:?}"),
        "scale":frame.scale_factor(),"width":frame.width(),"height":frame.height(),"source":String::from_utf8_lossy(&source.stdout).trim(),
        "trace_available":traces.is_some(),"hashes":hashes});
    std::fs::write(
        directory.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    assert_eq!(h.frame_index(), frame_index, "dump advanced the frame");
    assert_eq!(h.now(), now, "dump advanced the clock");
    Ok(Dump {
        directory: directory.to_owned(),
        hashes,
    })
}
