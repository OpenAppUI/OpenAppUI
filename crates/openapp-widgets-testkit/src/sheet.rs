//! Observer-only image comparisons and reproducible three-reference evidence.
use std::path::{Path, PathBuf};
/// A whole runtime frame and a declared isolated component are different contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Runtime,
    Component,
}
/// Named RGBA input with an explicit capture contract.
pub struct Image<'a> {
    pub name: &'a str,
    pub kind: ImageKind,
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}
/// Raw metrics, independent of display amplification or golden tolerances.
#[derive(Debug, PartialEq, Eq)]
pub struct Comparison {
    pub changed_pixels: usize,
    pub max_delta: [u8; 4],
    pub bbox: Option<(u32, u32, u32, u32)>,
    pub amplification: u8,
}
/// Compare equal-sized images and write old | new | amplified absolute difference.
/// The metric uses every raw channel, including equal-alpha RGB-only changes.
pub fn compare(
    old: Image<'_>,
    new: Image<'_>,
    path: &Path,
    amplification: u8,
) -> Result<Comparison, String> {
    if old.kind != new.kind {
        return Err("component/runtime capture contracts differ".into());
    }
    if old.name.is_empty() || new.name.is_empty() {
        return Err("image case must be named".into());
    }
    if old.width == 0
        || old.height == 0
        || (old.width, old.height) != (new.width, new.height)
        || old.rgba.len() != old.width as usize * old.height as usize * 4
        || new.rgba.len() != old.rgba.len()
    {
        return Err(format!(
            "{} / {}: invalid or unequal RGBA dimensions",
            old.name, new.name
        ));
    }
    if amplification == 0 {
        return Err("display amplification must be positive".into());
    }
    let mut result = Comparison {
        changed_pixels: 0,
        max_delta: [0; 4],
        bbox: None,
        amplification,
    };
    let mut sheet = vec![0; old.rgba.len() * 3];
    for y in 0..old.height {
        for x in 0..old.width {
            let i = ((y * old.width + x) * 4) as usize;
            let mut delta = [0; 4];
            for (c, value) in delta.iter_mut().enumerate() {
                *value = old.rgba[i + c].abs_diff(new.rgba[i + c]);
                result.max_delta[c] = result.max_delta[c].max(*value);
            }
            if delta != [0; 4] {
                result.changed_pixels += 1;
                result.bbox = Some(match result.bbox {
                    None => (x, y, x + 1, y + 1),
                    Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)),
                });
            }
            for (leg, pixel) in [(0, &old.rgba[i..i + 4]), (1, &new.rgba[i..i + 4])] {
                let o = ((y * old.width * 3 + x + leg * old.width) * 4) as usize;
                sheet[o..o + 4].copy_from_slice(pixel);
            }
            let o = ((y * old.width * 3 + x + 2 * old.width) * 4) as usize;
            for c in 0..3 {
                sheet[o + c] = delta[c].saturating_mul(amplification);
            }
            sheet[o + 3] = 255;
        }
    }
    openapp_paint::test_support::golden::write_png(path, old.width * 3, old.height, &sheet)
        .map_err(|e| e.to_string())?;
    let metadata = serde_json::json!({"old":old.name,"new":new.name,"columns":["old","new",format!("absolute difference ×{amplification}")],
        "changed_pixels":result.changed_pixels,"max_delta":result.max_delta,"bbox":result.bbox,
        "old_sha256":crate::dump::hash(old.rgba),"new_sha256":crate::dump::hash(new.rgba)});
    std::fs::write(
        path.with_extension("json"),
        serde_json::to_vec_pretty(&metadata).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{} → {}: old | new | absolute difference ×{}; {} changed pixels, max {:?}, bbox {:?}",
        old.name, new.name, amplification, result.changed_pixels, result.max_delta, result.bbox
    );
    Ok(result)
}
/// Run G0 at base, G1/G2 at tip in a clean checkout, then restore its starting ref.
/// `command` writes named PNGs under OPENAPP_REFERENCE_OUTPUT. It must not bless.
/// The driver rejects dirty checkouts, unequal repeats and absent captures.
pub fn three_reference(
    checkout: &Path,
    base: &str,
    tip: &str,
    output: &Path,
    command: &[String],
) -> Result<PathBuf, String> {
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/testkit_evidence.py");
    let status = std::process::Command::new("python3")
        .arg(driver)
        .arg("three-reference")
        .arg(checkout)
        .arg(base)
        .arg(tip)
        .arg(output)
        .arg(serde_json::to_string(command).map_err(|e| e.to_string())?)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("three-reference driver exited {status}"));
    }
    Ok(output.join("manifest.json"))
}
/// Explicit moment to capture; no implicit warmup for first-frame cells.
#[derive(Clone, Copy, Debug)]
pub enum FrameIntent {
    First,
    Settled,
}
/// Recorded runtime inputs for a sheet column.
pub struct ThemeSpec {
    pub name: &'static str,
    pub theme: openapp_style::Theme,
    pub direction: openapp_geo::LayoutDirection,
    pub scale: f32,
    pub frame: FrameIntent,
}
/// Named, accessible-targeted real-runtime cell recipe.
pub struct Case {
    pub name: &'static str,
    pub target: &'static str,
    pub viewport: openapp_geo::Size,
    pub build: fn(&ThemeSpec) -> Box<dyn openapp_widget::Widget>,
}
/// Render one mode's roster through the complete dump, then assemble exact cells.
/// A missing target or zero artwork fails by case name. Baselines are hashes,
/// never automatically re-blessed references.
pub fn render(
    cases: &[Case],
    mode: &ThemeSpec,
    root: &Path,
    baseline: &std::collections::BTreeMap<String, String>,
) -> Result<PathBuf, String> {
    if cases.is_empty() {
        return Err("empty sheet roster".into());
    }
    let mut cells = Vec::new();
    let mut rows = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for case in cases {
        if case.name.is_empty() || !names.insert(case.name) {
            return Err(format!("duplicate/empty sheet case {}", case.name));
        }
        let traces = openapp_trace::TestSubscriber::install();
        let app = openapp_widget::WidgetApp::new_once(|| {
            openapp_widget::WidgetApp::root((case.build)(mode))
        })
        .theme(openapp_signals::Signal::new(mode.theme.clone()));
        let direction = mode.direction;
        let mut h = crate::MountSpec::new(case.viewport)
            .scale_factor(mode.scale)
            .configure(move |app: &mut openapp_widget::WidgetApp| {
                app.set_layout_direction(app.primary_window(), direction)
            })
            .capture(match mode.frame {
                FrameIntent::First => crate::Capture::Unpainted,
                FrameIntent::Settled => crate::Capture::Settled,
            })
            .install(app);
        if matches!(mode.frame, FrameIntent::First) {
            h.tick();
        }
        let target = h
            .find(openapp_platform::query::Query::label(case.target))
            .unique_ax()
            .ok_or_else(|| format!("{}: missing accessible target {}", case.name, case.target))?;
        let id = target
            .widget_id()
            .ok_or_else(|| format!("{}: target is not a component owner", case.name))?;
        let rect = h
            .widget_bounds(id)
            .ok_or_else(|| format!("{}: missing target geometry", case.name))?;
        if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
            return Err(format!("{}: empty target artwork", case.name));
        }
        let cell_root = root.join(mode.name).join(case.name);
        let dump = crate::dump::dump_with_traces(&mut h, &cell_root, Some(traces.subscriber()))?;
        let frame = h.snapshot();
        let hash = dump.hashes["frame.png"].clone();
        rows.push(serde_json::json!({"case":case.name,"target":case.target,"frame_index":h.frame_index(),
            "sha256":hash,"baseline":baseline.get(case.name),"annotation":if baseline.get(case.name)==Some(&hash){"= BEFORE"}else{"MOVED"}}));
        cells.push(frame);
    }
    let width = cells.iter().map(|f| f.width()).max().unwrap();
    let height = cells.iter().map(|f| f.height()).sum();
    let mut rgba = vec![0; width as usize * height as usize * 4];
    let mut y = 0;
    for frame in &cells {
        for row in 0..frame.height() {
            let target = ((y + row) * width * 4) as usize;
            let source = (row * frame.width() * 4) as usize;
            rgba[target..target + frame.width() as usize * 4]
                .copy_from_slice(&frame.rgba()[source..source + frame.width() as usize * 4]);
        }
        y += frame.height();
    }
    let path = root.join(format!("{}.png", mode.name));
    openapp_paint::test_support::golden::write_png(&path, width, height, &rgba)
        .map_err(|e| e.to_string())?;
    std::fs::write(path.with_extension("json"),serde_json::to_vec_pretty(&serde_json::json!({"mode":mode.name,"direction":format!("{:?}",mode.direction),"scale":mode.scale,"frame":format!("{:?}",mode.frame),"cells":rows})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    Ok(path)
}
