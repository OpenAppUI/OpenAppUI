//! D-14 — the flame graph reads in absolute time.
//!
//! The owner's live run (Ledger): "pretty colors" — the flame graph had no
//! axis or scale, so nobody could read how long anything took. Every bar was
//! only a width relative to its frame.
//!
//! OBSERVABLE (a known ring: an 8 ms frame and a 25 ms frame whose children
//! are `layout::pass` 12 ms, `paint::pass` 9 ms and, under it, a 0.3 ms
//! `effect::run`; the default Worst view shows the 25 ms frame):
//!
//!  (a) A time axis: at least three tick labels in ms, increasing left to
//!      right, each label sitting on the column where that much of the frame
//!      has elapsed (the same scale the bars are drawn with), and no two
//!      labels overlapping — also in a small pane.
//!  (b) A wide bar carries its absolute duration next to its name.
//!  (c) The frame budget is marked AND named: a thin line at the 16.7 ms
//!      column and a label reading the budget on that column.
//!  (d) A bar too narrow for a label reads its name and duration on hover.
//!
//! The text is the RENDERED structure: every paragraph the pane hands the
//! painter during its real mounted paint, with its origin and laid-out width.

use std::num::NonZeroU64;

use openapp_devtools::{
    install_devtools_with, push_record_for_test, set_fixture_ring_for_test, DevToolsConfig,
    FrameFlameGraphPane,
};
use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::HeadlessHarness;
use openapp_trace::{SpanId, TraceKind, TraceRecord};
use openapp_widget::WidgetApp;

use crate::common::on_main;

const MS: u64 = 1_000_000;
const BUDGET_MS: f64 = 16.666_666;

/// One painted paragraph: its text, origin and laid-out width.
#[derive(Debug, Clone)]
struct Text {
    text: String,
    x: f32,
    y: f32,
    w: f32,
}

#[derive(Default)]
struct Recorder {
    texts: Vec<Text>,
    fills: Vec<Rect<Committed>>,
}

fn key_text(key: PaintCacheKey) -> String {
    let debug = format!("{key:?}");
    let start = debug.find("text: \"").map(|i| i + 7).unwrap_or(0);
    let rest = &debug[start..];
    let end = rest.find("\", font_family").unwrap_or(rest.len());
    rest[..end].to_string()
}

impl openapp_paint::PainterSealForTest for Recorder {}
impl Painter for Recorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: Rect<Committed>) {}
    fn clip_rrect(&mut self, _: Rect<Committed>, _: f32) {}
    fn fill_rect(&mut self, rect: Rect<Committed>, _: &Paint) {
        self.fills.push(rect);
    }
    fn fill_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint) {}
    fn stroke_rect(&mut self, _: Rect<Committed>, _: &Paint, _: &Stroke) {}
    fn stroke_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint, _: &Stroke) {}
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(&mut self, _: Point<Committed>, _: f32, _: &Paint) {}
    fn draw_paragraph(&mut self, paragraph: &dyn Paragraph, origin: Point<Committed>) {
        let text = paragraph.cache_key().map(key_text).unwrap_or_default();
        self.texts.push(Text {
            text,
            x: origin.x,
            y: origin.y,
            w: paragraph.intrinsic_size().width,
        });
    }
    fn draw_image(&mut self, _: &Image, _: Rect<Committed>) {}
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

impl Recorder {
    fn dump(&self) -> String {
        self.texts
            .iter()
            .map(|t| format!("{:?}@{:.0}", t.text, t.x))
            .collect::<Vec<_>>()
            .join(" | ")
    }
    fn containing(&self, needle: &str) -> Option<&Text> {
        self.texts.iter().find(|t| t.text.contains(needle))
    }
}

/// A duration read off a label (`12.0 ms`, `300 µs`), in ms.
fn duration_ms(text: &str) -> Option<f64> {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.windows(2).rev().find_map(|w| {
        let value: f64 = w[0].parse().ok()?;
        match w[1].trim_end_matches(|c: char| !c.is_alphanumeric()) {
            "ms" => Some(value),
            "µs" => Some(value / 1000.0),
            _ => None,
        }
    })
}

/// A tick label is exactly `<number> <unit>`.
fn tick_value_ms(text: &str) -> Option<f64> {
    let mut words = text.split_whitespace();
    let (value, unit) = (words.next()?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    let value: f64 = value.parse().ok()?;
    match unit {
        "ms" => Some(value),
        "µs" => Some(value / 1000.0),
        _ => None,
    }
}

fn span(id: u64) -> SpanId {
    SpanId::__from_ordinal_for_test(NonZeroU64::new(id).expect("span ids are non-zero"))
}

fn push_span(
    id: u64,
    parent: Option<u64>,
    name: &str,
    start_ns: u64,
    duration_ns: u64,
) -> TraceRecord {
    let enter = TraceRecord::new(TraceKind::SpanEnter, name.to_owned())
        .with_id(Some(span(id)))
        .with_parent(parent.map(span))
        .with_wall_time_ns(start_ns);
    push_record_for_test(enter);
    TraceRecord::new(TraceKind::SpanExit, name.to_owned())
        .with_id(Some(span(id)))
        .with_parent(parent.map(span))
        .with_wall_time_ns(start_ns + duration_ns)
        .with_duration_ns(Some(duration_ns))
}

/// The known ring: an 8 ms frame, then a 25 ms frame with real timings.
fn seed_ring() {
    let _ = install_devtools_with(DevToolsConfig::default());
    // Empty the ring, then take records verbatim (no canonical wall times).
    set_fixture_ring_for_test(true);
    set_fixture_ring_for_test(false);
    let a = 1_000 * MS;
    let exit_a = push_span(1, None, "frame", a, 8 * MS);
    push_record_for_test(exit_a);
    let b = a + 20 * MS;
    let exit_b = push_span(10, None, "frame", b, 25 * MS);
    let exit_layout = push_span(11, Some(10), "layout::pass", b + MS / 2, 12 * MS);
    push_record_for_test(exit_layout);
    let exit_paint = push_span(12, Some(10), "paint::pass", b + 13 * MS, 9 * MS);
    let exit_effect = push_span(13, Some(12), "effect::run", b + 14 * MS, 300_000);
    push_record_for_test(exit_effect);
    push_record_for_test(exit_paint);
    push_record_for_test(exit_b);
}

fn painted_bars(h: &HeadlessHarness<WidgetApp>) -> Vec<openapp_devtools::PaintedBar> {
    let runtime = h.app().runtime(h.window_id()).expect("pane runtime");
    let root = runtime.root().expect("pane root");
    let arena = runtime.arena();
    let pane = (arena.get(root).expect("root resolves") as &dyn std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("the root is the flame pane");
    pane.painted_bars_detailed()
}

fn record(h: &mut HeadlessHarness<WidgetApp>) -> Recorder {
    let mut recorder = Recorder::default();
    crate::mounted_pane::paint(h, &mut recorder);
    recorder
}

/// (a) at one pane size: the tick labels, checked against the frame bar.
fn assert_axis(h: &mut HeadlessHarness<WidgetApp>, label: &str) {
    let bars = painted_bars(h);
    let root = bars
        .iter()
        .find(|b| b.depth == 0 && b.name == "frame")
        .unwrap_or_else(|| {
            panic!("[{label}] the Worst view paints the 25 ms frame; bars: {bars:?}")
        });
    assert_eq!(
        root.duration_ns,
        25 * MS,
        "[{label}] Worst selects the 25 ms frame"
    );
    let px_per_ms = root.rect.size.width / 25.0;
    assert_ticks_on_scale(h, label, root.rect.origin.x, px_per_ms);
}

/// The tick labels: at least three, increasing, disjoint, and each on the
/// column `zero_x + value · px_per_ms` the bars are drawn with.
fn assert_ticks_on_scale(
    h: &mut HeadlessHarness<WidgetApp>,
    label: &str,
    zero_x: f32,
    px_per_ms: f32,
) {
    let rec = record(h);
    let mut ticks: Vec<(f64, &Text)> = rec
        .texts
        .iter()
        .filter_map(|t| tick_value_ms(&t.text).map(|v| (v, t)))
        .collect();
    ticks.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    assert!(ticks.len() >= 3,
        "[{label}] D-14: the flame graph has a time axis — at least three `<n> ms` tick labels. Painted: {}",
        rec.dump());
    for pair in ticks.windows(2) {
        assert!(
            pair[1].0 > pair[0].0,
            "[{label}] tick values increase left to right: {ticks:?}"
        );
        assert!(
            pair[1].1.x >= pair[0].1.x + pair[0].1.w,
            "[{label}] tick labels never overlap: {:?} then {:?}",
            pair[0].1,
            pair[1].1
        );
    }
    for (value, text) in &ticks {
        let at = zero_x + *value as f32 * px_per_ms;
        assert!(text.x - 1.0 <= at && at <= text.x + text.w + 1.0,
            "[{label}] the `{}` label sits on the column where {value} ms of the frame has elapsed \
             (x = {at:.1}); it spans {:.1}..{:.1}", text.text, text.x, text.x + text.w);
    }
}

/// The Timeline overview: one axis from the window's first frame — the 25 ms
/// frame starts on the `20 ms` column.
#[test]
fn the_timeline_axis_reads_from_the_window_start() {
    on_main(|| {
        seed_ring();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        {
            let runtime = h.app().runtime(h.window_id()).expect("pane runtime");
            let root = runtime.root().expect("pane root");
            let arena = runtime.arena();
            (arena.get(root).expect("root resolves") as &dyn std::any::Any)
                .downcast_ref::<FrameFlameGraphPane>()
                .expect("the root is the flame pane")
                .set_flame_mode(openapp_devtools::FlameMode::Timeline);
        }
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.tick();
        }
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/timeline_640x300").expect("dump");
        let bars = painted_bars(&h);
        let frames: Vec<_> = bars.iter().filter(|b| b.depth == 0).collect();
        assert_eq!(
            frames.len(),
            2,
            "the Timeline overview shows both frames: {bars:?}"
        );
        let (a, b) = (frames[0].rect.origin.x, frames[1].rect.origin.x);
        assert_ticks_on_scale(&mut h, "timeline", a, (b - a) / 20.0);
    });
}

#[test]
fn the_flame_graph_reads_in_absolute_time() {
    on_main(|| {
        seed_ring();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/worst_640x300").expect("dump");
        assert_axis(&mut h, "640x300");

        let rec = record(&mut h);
        let bars = painted_bars(&h);
        let root = bars
            .iter()
            .find(|b| b.depth == 0)
            .expect("frame bar")
            .clone();

        // (b) a wide bar names its duration.
        let layout = rec.containing("layout::pass").unwrap_or_else(|| {
            panic!(
                "the wide `layout::pass` bar is labelled; painted: {}",
                rec.dump()
            )
        });
        let ms = duration_ms(&layout.text);
        assert!(ms.is_some_and(|ms| (ms - 12.0).abs() < 0.05),
            "D-14: a wide bar carries its absolute duration (`layout::pass` took 12 ms); its label reads {:?}",
            layout.text);

        // (c) the budget: a thin line on the 16.7 ms column, and a label naming it there.
        let budget_x = root.rect.origin.x + (BUDGET_MS / 25.0) as f32 * root.rect.size.width;
        assert!(
            rec.fills.iter().any(|r| r.size.width <= 2.0
                && (r.origin.x + r.size.width / 2.0 - budget_x).abs() <= 1.0),
            "the over-budget frame draws its budget line at x = {budget_x:.1}"
        );
        let frame_bottom = root.rect.origin.y + root.rect.size.height;
        let named = rec.texts.iter().any(|t| {
            t.text.contains("budget")
                && duration_ms(&t.text).is_some_and(|ms| (ms - BUDGET_MS).abs() < 0.06)
                && t.y >= frame_bottom
                && t.x - 1.0 <= budget_x
                && budget_x <= t.x + t.w + 1.0
        });
        assert!(named,
            "D-14: the frame-budget marker is named — a `16.7 ms budget` label on its column (x = {budget_x:.1}), \
             under the bars (y >= {frame_bottom:.1}). Painted: {}", rec.dump());

        // (d) the 0.3 ms `effect::run` is too narrow to label; hover reads it.
        assert!(
            rec.containing("effect::run").is_none(),
            "precondition: the 0.3 ms bar is too narrow for a label; painted: {}",
            rec.dump()
        );
        let effect = bars
            .iter()
            .find(|b| b.name == "effect::run")
            .expect("effect bar painted");
        let centre = openapp_geo::Point::new(
            effect.rect.origin.x + effect.rect.size.width / 2.0,
            effect.rect.origin.y + effect.rect.size.height / 2.0,
        );
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.mouse_move(centre);
        }
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/hover_effect_640x300").expect("dump");
        let rec = record(&mut h);
        let hovered = rec
            .texts
            .iter()
            .find(|t| t.text.contains("effect::run"))
            .unwrap_or_else(|| {
                panic!(
                    "D-14: hovering a bar too narrow for a label reads its name; painted: {}",
                    rec.dump()
                )
            });
        assert!(
            duration_ms(&hovered.text).is_some_and(|ms| (ms - 0.3).abs() < 0.005),
            "D-14: the hover readout carries the bar's absolute duration (0.3 ms); it reads {:?}",
            hovered.text
        );

        // A move from bar to bar (the pane's hover bit does not change) owes the
        // window a frame through the production redraw decision — the readout is
        // not a stale frame until something else repaints.
        let layout_bar = bars
            .iter()
            .find(|b| b.name == "layout::pass")
            .expect("layout bar painted");
        let over_layout = openapp_geo::Point::new(
            layout_bar.rect.origin.x + 40.0,
            layout_bar.rect.origin.y + layout_bar.rect.size.height / 2.0,
        );
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove::new(over_layout).build(),
            );
            let window = h.window_id();
            let _ = openapp_platform::App::about_to_wait(h.app_mut());
            assert!(
                openapp_platform::App::window_needs_redraw(h.app(), window),
                "D-14: moving the pointer onto another bar schedules a redraw of the readout"
            );
            let _ = h.tick();
        }
        let rec = record(&mut h);
        assert!(
            rec.texts
                .iter()
                .any(|t| t.text.starts_with("layout::pass") && t.text.contains('%')),
            "D-14: the readout follows the pointer to `layout::pass`; painted: {}",
            rec.dump()
        );
    });
}

/// The owner's live run (widget-showcase): Aggregate's frame read "31.5 ms"
/// over a 0–31.5 ms axis — one slow frame, it seemed. It was the SUM of the
/// window's frames, and nothing said how many. Aggregate is the window's
/// AVERAGE frame: every bar, label and tick is per frame, and the readout
/// names how many frames it averages and their total.
#[test]
fn the_aggregate_reads_as_the_average_frame_of_the_window() {
    on_main(|| {
        seed_ring();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        {
            let runtime = h.app().runtime(h.window_id()).expect("pane runtime");
            let root = runtime.root().expect("pane root");
            let arena = runtime.arena();
            (arena.get(root).expect("root resolves") as &dyn std::any::Any)
                .downcast_ref::<FrameFlameGraphPane>()
                .expect("the root is the flame pane")
                .set_flame_mode(openapp_devtools::FlameMode::Aggregate);
        }
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.tick();
        }
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/aggregate_640x300").expect("dump");
        let bars = painted_bars(&h);
        let root = bars
            .iter()
            .find(|b| b.depth == 0 && b.name == "frame")
            .unwrap_or_else(|| panic!("Aggregate paints one merged frame; bars: {bars:?}"))
            .clone();
        assert_eq!(root.duration_ns, 33 * MS / 2,
            "the merged frame is the AVERAGE of the 8 ms and 25 ms frames (16.5 ms), not their 33 ms sum");
        let rec = record(&mut h);
        let readout = rec
            .texts
            .iter()
            .find(|t| t.text.contains("of 2 frames"))
            .unwrap_or_else(|| {
                panic!(
                    "the readout names how many frames Aggregate averages; painted: {}",
                    rec.dump()
                )
            });
        assert!(readout.text.contains("16.5 ms") && readout.text.contains("33.0 ms"),
            "the readout gives the per-frame average (16.5 ms) and the total (33.0 ms); it reads {:?}", readout.text);
        let layout = rec.containing("layout::pass").unwrap_or_else(|| {
            panic!(
                "the `layout::pass` bar is labelled; painted: {}",
                rec.dump()
            )
        });
        assert!(duration_ms(&layout.text).is_some_and(|ms| (ms - 6.0).abs() < 0.05),
            "a bar reads per frame too: 12 ms of layout over 2 frames is 6.0 ms; its label reads {:?}", layout.text);
        assert_ticks_on_scale(
            &mut h,
            "aggregate",
            root.rect.origin.x,
            root.rect.size.width / 16.5,
        );
    });
}

/// The owner's live run (widget-showcase): Aggregate averaged 4–5 frames. A
/// full repaint of the showcase is ~2,000 trace records, so the 10,000-record
/// ring held five frames; the 60-frame window was a fiction. The flame graph
/// keeps its own window of completed frames.
///
/// Here: 60 frames of 120 painted widgets each (~14,500 records, more than the
/// ring holds), every frame 2 ms. Aggregate averages all 60.
#[test]
fn the_flame_window_keeps_sixty_frames_past_the_ring() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        set_fixture_ring_for_test(true);
        set_fixture_ring_for_test(false);
        let mut next = 1;
        for frame in 0..60u64 {
            let start = 1_000 * MS + frame * 20 * MS;
            let frame_id = next;
            next += 1;
            let frame_exit = push_span(frame_id, None, "frame", start, 2 * MS);
            for widget in 0..120u64 {
                let id = next;
                next += 1;
                push_record_for_test(push_span(
                    id,
                    Some(frame_id),
                    "widget::paint",
                    start + widget * 10_000,
                    10_000,
                ));
            }
            push_record_for_test(frame_exit);
        }
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        {
            let runtime = h.app().runtime(h.window_id()).expect("pane runtime");
            let root = runtime.root().expect("pane root");
            let arena = runtime.arena();
            (arena.get(root).expect("root resolves") as &dyn std::any::Any)
                .downcast_ref::<FrameFlameGraphPane>()
                .expect("the root is the flame pane")
                .set_flame_mode(openapp_devtools::FlameMode::Aggregate);
        }
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.tick();
        }
        let rec = record(&mut h);
        assert!(
            rec.texts.iter().any(|t| t.text.contains("of 60 frames")),
            "the flame graph's window holds all 60 frames, not just the ones the 10,000-record \
             ring still holds; painted: {}",
            rec.dump()
        );
        let bars = painted_bars(&h);
        let paint = bars
            .iter()
            .find(|b| b.name == "widget::paint")
            .expect("the merged paint bar");
        assert_eq!(
            paint.duration_ns,
            120 * 10_000,
            "every averaged frame keeps all 120 of its paints (1.2 ms per frame)"
        );
    });
}

#[test]
fn the_time_axis_stays_readable_in_a_small_pane() {
    on_main(|| {
        seed_ring();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 300.0,
                height: 200.0,
            },
        );
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/worst_300x200").expect("dump");
        assert_axis(&mut h, "300x200");
    });
}

/// Verifier V2: in the real Performance workspace the flame pane is ~350 px
/// wide at the default 1000x650 window, and the readout beside the mode chips
/// got ~55 px: `Worst fra…` with no hover, `[other ×1…` while hovering, and
/// nothing at all at 600x400. A bar too narrow for its own label must still
/// read its name and FULL absolute duration on hover, and the frame summary
/// must read whole, at the sizes people actually open DevTools at.
fn hover_reads_whole_in_the_workspace(size: Size, tag: &str) {
    use openapp_devtools::DevToolsRoot;
    let mut ws = super::ax_workspace_fixture::AxWorkspace::new(
        WidgetApp::new(|| WidgetApp::root(openapp_widgets::button("Save"))),
        size,
    );
    ws.with_pane("DevToolsRoot", |r: &DevToolsRoot| r.set_active_group(0));
    for _ in 0..6 {
        let _ = ws.hi.tick();
        let _ = ws.hd.tick();
    }
    let window = openapp_geo::Rect::new(0.0, 0.0, size.width, size.height);
    let whole = |t: &Text| {
        !t.text.contains('\u{2026}')
            && t.x >= window.origin.x - 0.5
            && t.x + t.w <= window.size.width + 0.5
    };

    let rec = record(&mut ws.hd);
    let summary = rec
        .texts
        .iter()
        .find(|t| t.text.contains("budget") && t.text.contains('%'));
    assert!(
        summary.is_some_and(whole),
        "[{tag}] D-14: the frame summary (`Worst frame  13.9 ms · 84% of the 16.7 ms budget`) reads whole; \
         painted: {}",
        rec.dump()
    );

    let bars = ws.with_pane("FrameFlameGraphPane", |p: &FrameFlameGraphPane| {
        p.painted_bars_detailed()
    });
    // Every bar wide enough for a label reads its absolute duration: a bar too
    // narrow for name AND time drops the name, never the time (verifier V2:
    // `widget::pai…` with no ms at 600x400).
    for bar in bars
        .iter()
        .filter(|b| b.duration_ns > 0 && b.rect.size.width >= 64.0)
    {
        let label = rec.texts.iter().find(|t| {
            (t.x - (bar.rect.origin.x + 4.0)).abs() < 0.5
                && (t.y - (bar.rect.origin.y + 2.0)).abs() < 0.5
        });
        assert!(
            label.is_some_and(|t| duration_ms(&t.text).is_some()),
            "[{tag}] D-14: the {:.1} px `{}` bar's label reads its duration; it reads {:?}",
            bar.rect.size.width,
            bar.name,
            label.map(|t| t.text.as_str())
        );
    }
    let narrow = bars
        .iter()
        .filter(|b| {
            b.depth > 0 && b.duration_ns > 0 && b.rect.size.width >= 2.0 && b.rect.size.width < 32.0
        })
        .max_by(|a, b| a.rect.size.width.total_cmp(&b.rect.size.width))
        .unwrap_or_else(|| {
            panic!("[{tag}] precondition: a bar too narrow for its label; bars: {bars:?}")
        })
        .clone();
    let centre = openapp_geo::Point::new(
        narrow.rect.origin.x + narrow.rect.size.width / 2.0,
        narrow.rect.origin.y + narrow.rect.size.height / 2.0,
    );
    {
        let _inspector = openapp_trace::DevToolsScopeGuard::new();
        let _ = ws.hd.mouse_move(centre);
    }
    openapp_widgets_testkit::dump(&mut ws.hd, &format!("devtools/d-14/workspace_hover_{tag}"))
        .expect("dump");
    let rec = record(&mut ws.hd);
    let want_ms = narrow.duration_ns as f64 / 1e6;
    let readout = rec.texts.iter().find(|t| {
        t.text.starts_with(narrow.name.as_str())
            && duration_ms(&t.text)
                .is_some_and(|ms| (ms - want_ms).abs() <= want_ms * 0.01 + 0.0005)
    });
    assert!(
        readout.is_some_and(whole),
        "[{tag}] D-14: hovering `{}` ({:.3} ms, {:.1} px wide) reads its name and full duration, \
         unelided and inside the window; painted: {}",
        narrow.name,
        want_ms,
        narrow.rect.size.width,
        rec.dump()
    );
}

/// Verifier V2: a bar too narrow for its name AND its duration kept the
/// elided name and dropped the duration (`widget::pai…` at 600x400). Here the
/// 9 ms `paint::pass` of the 25 ms frame is ~67 px wide: no room for
/// `paint::pass  9.00 ms`, room for `9.00 ms`.
#[test]
fn a_bar_too_narrow_for_name_and_time_keeps_the_time() {
    on_main(|| {
        seed_ring();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 200.0,
                height: 240.0,
            },
        );
        openapp_widgets_testkit::dump(&mut h, "devtools/d-14/worst_200x240").expect("dump");
        let rec = record(&mut h);
        let bars = painted_bars(&h);
        let paint = bars
            .iter()
            .find(|b| b.name == "paint::pass")
            .expect("paint::pass painted");
        assert!(
            paint.rect.size.width >= 56.0 && paint.rect.size.width < 100.0,
            "precondition: `paint::pass` is too narrow for name + time, wide enough for the time ({:.1} px)",
            paint.rect.size.width
        );
        for bar in bars
            .iter()
            .filter(|b| b.duration_ns > 0 && b.rect.size.width >= 56.0)
        {
            let label = rec.texts.iter().find(|t| {
                (t.x - (bar.rect.origin.x + 4.0)).abs() < 0.5
                    && (t.y - (bar.rect.origin.y + 2.0)).abs() < 0.5
            });
            assert!(
                label.is_some_and(|t| duration_ms(&t.text)
                    .is_some_and(|ms| (ms - bar.duration_ns as f64 / 1e6).abs() < 0.01)),
                "D-14: the {:.1} px `{}` bar's label reads its duration; it reads {:?}",
                bar.rect.size.width,
                bar.name,
                label.map(|t| t.text.as_str())
            );
        }
    });
}

#[test]
fn a_narrow_bar_reads_its_duration_in_the_default_workspace() {
    on_main(|| {
        hover_reads_whole_in_the_workspace(
            Size {
                width: 1000.0,
                height: 650.0,
            },
            "1000x650",
        )
    });
}

#[test]
fn a_narrow_bar_reads_its_duration_in_a_small_window() {
    on_main(|| {
        hover_reads_whole_in_the_workspace(
            Size {
                width: 600.0,
                height: 400.0,
            },
            "600x400",
        )
    });
}

/// A frame whose first two children are slivers (they collapse into one
/// `[other ×2]` tick floored to a visible width) right before a wide sibling
/// that starts within that floor.
fn seed_tick_beside_wide_sibling() {
    let _ = install_devtools_with(DevToolsConfig::default());
    set_fixture_ring_for_test(true);
    set_fixture_ring_for_test(false);
    let f = 1_000 * MS;
    let exit_frame = push_span(30, None, "frame", f, 25 * MS);
    let exit_a = push_span(31, Some(30), "tick::a", f, 1_000);
    push_record_for_test(exit_a);
    let exit_b = push_span(32, Some(30), "tick::b", f + 2_000, 1_000);
    push_record_for_test(exit_b);
    let exit_wide = push_span(33, Some(30), "layout::pass", f + 4_000, 20 * MS);
    push_record_for_test(exit_wide);
    push_record_for_test(exit_frame);
}

/// A tick's visible floor can reach into the next bar on its row. The tick
/// paints above that bar and a hover on it reads the tick, not the bar the
/// floor overlaps (the loaded-machine `[other ×5]` hover read `widget::paint`).
#[test]
fn a_tick_beside_a_wide_sibling_answers_its_own_hover() {
    on_main(|| {
        seed_tick_beside_wide_sibling();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        let bars = painted_bars(&h);
        let tick = bars
            .iter()
            .find(|b| b.name.starts_with("[other ×"))
            .unwrap_or_else(|| {
                panic!("precondition: the two slivers collapse into one tick; bars: {bars:?}")
            })
            .clone();
        let wide = bars
            .iter()
            .find(|b| b.name == "layout::pass")
            .expect("the wide sibling is painted");
        assert!(
            wide.rect.origin.x < tick.rect.origin.x + tick.rect.size.width / 2.0,
            "precondition: the tick's floor reaches past its centre into the wide sibling; \
             tick {:?}, sibling {:?}",
            tick.rect,
            wide.rect
        );
        let centre = openapp_geo::Point::new(
            tick.rect.origin.x + tick.rect.size.width / 2.0,
            tick.rect.origin.y + tick.rect.size.height / 2.0,
        );
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.mouse_move(centre);
        }
        let rec = record(&mut h);
        assert!(
            rec.texts
                .iter()
                .any(|t| t.text.starts_with(tick.name.as_str()) && duration_ms(&t.text).is_some()),
            "D-14: hovering the `{}` tick reads the tick with its duration; painted: {}",
            tick.name,
            rec.dump()
        );
    });
}

/// A frame with one sliver before a wide child and four after it. The five
/// collapse into one `[other ×5]` remainder that sits at the first sliver and
/// is as wide as all five together: wider than a tick, and reaching into the
/// wide sibling that starts right after the first sliver.
fn seed_wide_remainder_over_wide_sibling() {
    let _ = install_devtools_with(DevToolsConfig::default());
    set_fixture_ring_for_test(true);
    set_fixture_ring_for_test(false);
    let f = 1_000 * MS;
    let exit_frame = push_span(40, None, "frame", f, 25 * MS);
    let exit_first = push_span(41, Some(40), "sliver::first", f, 1_000);
    push_record_for_test(exit_first);
    let exit_wide = push_span(42, Some(40), "layout::pass", f + 4_000, 20 * MS);
    push_record_for_test(exit_wide);
    for (i, name) in ["sliver::a", "sliver::b", "sliver::c", "sliver::d"]
        .into_iter()
        .enumerate()
    {
        let start = f + 21 * MS + i as u64 * MS / 2;
        let exit = push_span(43 + i as u64, Some(40), name, start, MS / 10);
        push_record_for_test(exit);
    }
    push_record_for_test(exit_frame);
}

/// A remainder is as wide as its members together, so it can be wider than a
/// tick and still reach into a sibling that lies between its members. It
/// paints above that sibling and a hover on it reads the remainder (on a
/// loaded machine hovering a 3.5 px `[other ×6]` read `layout::pass`).
#[test]
fn a_remainder_wider_than_a_tick_answers_its_own_hover() {
    on_main(|| {
        seed_wide_remainder_over_wide_sibling();
        let mut h = crate::mounted_pane::mount(
            FrameFlameGraphPane::new,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        let bars = painted_bars(&h);
        let remainder = bars
            .iter()
            .find(|b| b.name.starts_with("[other ×"))
            .unwrap_or_else(|| {
                panic!("precondition: the five slivers collapse into one remainder; bars: {bars:?}")
            })
            .clone();
        let wide = bars
            .iter()
            .find(|b| b.name == "layout::pass")
            .expect("the wide sibling is painted");
        assert!(
            remainder.rect.size.width > 4.0,
            "precondition: the remainder is wider than a tick; remainder {:?}",
            remainder.rect
        );
        assert!(
            wide.rect.origin.x < remainder.rect.origin.x + remainder.rect.size.width / 2.0,
            "precondition: the remainder reaches past its centre into the wide sibling; \
             remainder {:?}, sibling {:?}",
            remainder.rect,
            wide.rect
        );
        let centre = openapp_geo::Point::new(
            remainder.rect.origin.x + remainder.rect.size.width / 2.0,
            remainder.rect.origin.y + remainder.rect.size.height / 2.0,
        );
        {
            let _inspector = openapp_trace::DevToolsScopeGuard::new();
            let _ = h.mouse_move(centre);
        }
        let rec = record(&mut h);
        assert!(
            rec.texts.iter().any(|t| {
                t.text.starts_with(remainder.name.as_str()) && duration_ms(&t.text).is_some()
            }),
            "D-14: hovering the `{}` remainder reads the remainder with its duration; painted: {}",
            remainder.name,
            rec.dump()
        );
    });
}
