//! Book-scale paged-keystroke PERF PROBE (the in-repo equivalent of the
//! CoWriterOA `perf_decompose` harness): a paged RichDocArea over a
//! book-scale mixed document (paragraphs + numbered lists + tables +
//! rules), a production-shaped AX pipeline (mock AccessKit adapter
//! installed; its demand models the AT client state — Inactive =
//! VoiceOver off, the lazy gate builds nothing; Incremental = an active
//! client consuming per-frame updates), and a real focused typing loop
//! through `dispatch_and_tick(TextInput)`.
//!
//! `#[ignore]`d: it prints a `scale → median keystroke-to-frame` sweep
//! for a human/agent reading the acceptance ("the 1×/2×/4× sweep goes
//! flat instead of linear; median ≤ ~2ms at 4×") rather than gating the
//! suite on wall-clock (a time assert would flake with machine load).
//! Run it with:
//!
//! ```text
//! cargo nextest run -p openapp-widgets --test perf_paged_keystroke_probe --run-ignored all
//! ```

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::time::Instant;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_text::{ListStyle, ParagraphProps, RichDocModel, RichStyle};
use openapp_widget::adapter_handle::AdapterDemand;
use openapp_widget::test_support::MockAccessKitAdapter;
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};

/// ~180-char body paragraph (repeated filler with per-block variation so
/// shapes/caches cannot accidentally dedupe).
fn body(i: usize) -> String {
    format!(
        "Paragraph {i}: the quick brown fox jumps over the lazy dog while the \
         pagination engine carves columns and the layout index reuses every \
         unchanged shape across the keystroke frames of a very long book."
    )
}

/// Build a book-scale mixed document: per 16-block group — 11 body
/// paragraphs, 4 numbered list items, 1 rule; every 4th group also leads
/// with a 2×3 table. `scale` multiplies the group count (1× ≈ a third of
/// the 4× book; the chip's sweep shape).
fn build_doc(scale: usize) -> openapp_text::SharedRichDocModel {
    let groups = 46 * scale;
    let mut m = RichDocModel::new();
    let numbered = ParagraphProps::default().with_list(ListStyle::Numbered);
    let mut para_no = 0usize;
    for g in 0..groups {
        if g % 4 == 0 {
            m.push_table(2, 3);
        }
        for _ in 0..11 {
            m.push_paragraph(&body(para_no), RichStyle::plain());
            para_no += 1;
        }
        for k in 0..4usize {
            m.push_paragraph(&format!("list item {g}.{k}"), RichStyle::plain());
            let idx = m.block_count() - 1;
            m.set_paragraph_props(idx, numbered);
        }
        m.push_rule();
    }
    openapp_text::SharedRichDocModel::new(m)
}

struct ProbeResult {
    blocks: usize,
    chars: usize,
    pages: usize,
    median_ms: f64,
    p90_ms: f64,
}

/// One sweep point. `demand` models the AT client state: `Incremental` =
/// VoiceOver ON (every keystroke builds + forwards the incremental update),
/// `Inactive` = VoiceOver OFF (the lazy gate builds nothing — the macOS
/// production steady state the chip's harness measured).
fn probe(scale: usize, demand: AdapterDemand) -> ProbeResult {
    let model = build_doc(scale);
    let blocks = model.borrow().block_count();
    let chars = model.borrow().full_text().len();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Production-shaped AX load, demand-controlled (see `probe` doc).
    let mock = MockAccessKitAdapter::new();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(mock.clone().into_adapter_handle());
    mock.set_demand(demand);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Land mid-document (a doc-START edit is the sanctioned checkpoint-
    // invalidation exception — the probe measures the steady typing path).
    handle.scroll_to_page(usize::MAX / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let pages = handle.current_page().map(|p| p + 1).unwrap_or(0);
    handle.scroll_to_page(pages / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(WIN.width / 2.0, WIN.height / 2.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Warmup keystrokes (caches fill, first-time AX emission settles).
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "w".into() }.build(),
            );
            h.tick()
        };
    }
    mock.clear_recorded_updates();
    let mut samples_ms: Vec<f64> = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
            );
            h.tick()
        };
        samples_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        mock.clear_recorded_updates();
    }
    samples_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ProbeResult {
        blocks,
        chars,
        pages,
        median_ms: samples_ms[samples_ms.len() / 2],
        p90_ms: samples_ms[samples_ms.len() * 9 / 10],
    }
}

/// Sampling loop for external profilers (`sample <pid>`): hammers
/// `publish_full_ax_tree` for ~8s at book scale.
#[test]
#[ignore = "profiling loop — run manually and attach `sample`"]
fn profile_loop_publish_full_ax_tree() {
    let model = build_doc(4);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let start = Instant::now();
    let mut n = 0u64;
    while start.elapsed().as_secs_f64() < 8.0 {
        let rt = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        std::hint::black_box(rt.publish_full_ax_tree().into_accesskit());
        n += 1;
    }
    println!("iterations: {n} ({:.3}ms each)", 8000.0 / n as f64);
}

/// Sampling loop for external profilers: hammers the full keystroke
/// (dispatch + tick) at book scale for ~10s after warmup.
#[test]
#[ignore = "profiling loop — run manually and attach `sample`"]
fn profile_loop_keystroke() {
    let model = build_doc(4);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mock = MockAccessKitAdapter::new();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(mock.clone().into_adapter_handle());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.scroll_to_page(usize::MAX / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let pages = handle.current_page().map(|p| p + 1).unwrap_or(0);
    handle.scroll_to_page(pages / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(WIN.width / 2.0, WIN.height / 2.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    println!("READY");
    let start = Instant::now();
    let mut n = 0u64;
    while start.elapsed().as_secs_f64() < 10.0 {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
            );
            h.tick()
        };
        mock.clear_recorded_updates();
        n += 1;
    }
    println!("iterations: {n} ({:.3}ms each)", 10000.0 / n as f64);
}

/// Component decomposition at 4× — where does the keystroke frame go?
#[test]
#[ignore = "perf probe — prints a component decomposition; no wall-clock gate"]
fn paged_keystroke_decompose_at_book_scale() {
    let model = build_doc(4);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mock = MockAccessKitAdapter::new();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(mock.clone().into_adapter_handle());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.scroll_to_page(usize::MAX / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let pages = handle.current_page().map(|p| p + 1).unwrap_or(0);
    handle.scroll_to_page(pages / 2);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(WIN.width / 2.0, WIN.height / 2.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "w".into() }.build(),
            );
            h.tick()
        };
    }
    mock.clear_recorded_updates();

    let time = |label: &str, f: &mut dyn FnMut()| {
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t = Instant::now();
            f();
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!("  {label}: {best:.3}ms (best of 5)");
    };

    // Widget-resolver micro-timings on a standalone (unmounted) area over
    // the same model — cold fill vs warm cache, no publish engine involved.
    {
        use openapp_widget::Widget;
        let area2 = rich_doc_area_shared(model.clone()).font_size(16.0);
        let w: &dyn Widget = &area2;
        for pass in ["cold", "warm"] {
            let t = Instant::now();
            std::hint::black_box(w.accessibility_text());
            let a = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            std::hint::black_box(w.accessibility());
            let b = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            std::hint::black_box(w.accessibility_grids());
            let c = t.elapsed().as_secs_f64() * 1000.0;
            println!(
                "  standalone {pass}: accessibility_text {a:.3}ms, accessibility {b:.3}ms, grids {c:.3}ms"
            );
        }
    }

    // Pure node-build cost: convert the widget's real runs to accesskit
    // nodes the way attach_text_runs does, no engine bookkeeping.
    {
        use openapp_widget::Widget;
        let area3 = rich_doc_area_shared(model.clone()).font_size(16.0);
        let w: &dyn Widget = &area3;
        let content = w.accessibility_text().expect("content");
        let t = Instant::now();
        let mut nodes = Vec::with_capacity(content.runs.len());
        for run in &content.runs {
            nodes.push(openapp_a11y::__private::ax_text_run_to_accesskit(run));
        }
        let build = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let cloned = nodes.clone();
        let clone_ms = t.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box((nodes, cloned));
        println!(
            "  pure node build for {} runs: {build:.3}ms; clone of built nodes: {clone_ms:.3}ms",
            content.runs.len()
        );
    }

    println!("decompose at {pages} pages:");
    time("warm sync_layout (visible_page_range)", &mut || {
        let _ = handle.visible_page_range();
    });
    time("idle tick (no edit)", &mut || {
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    });
    let mut publish_ms = f64::MAX;
    for _ in 0..5 {
        let rt = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        let t = Instant::now();
        let up = rt.publish_full_ax_tree().into_accesskit();
        publish_ms = publish_ms.min(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(up);
    }
    println!("  publish_full_ax_tree: {publish_ms:.3}ms (best of 5)");
    time("keystroke dispatch_and_tick", &mut || {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
            );
            h.tick()
        };
        mock.clear_recorded_updates();
    });
    // Split one keystroke frame: dispatch alone, incremental publish_ax
    // alone, then the remaining tick (whose AX arms see a drained state).
    for _ in 0..3 {
        let t = Instant::now();
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "y".into() }.build());
        let d = t.elapsed().as_secs_f64() * 1000.0;
        let rt = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        let t = Instant::now();
        std::hint::black_box(rt.publish_ax().into_accesskit());
        let p = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let r = t.elapsed().as_secs_f64() * 1000.0;
        mock.clear_recorded_updates();
        println!("  split frame: dispatch {d:.3}ms, publish_ax {p:.3}ms, rest-of-tick {r:.3}ms");
    }
}

#[test]
#[ignore = "perf probe — prints the sweep for a human/agent; no wall-clock gate"]
fn paged_keystroke_sweep_prints_flat_profile() {
    for (label, demand) in [
        (
            "VO-off (Inactive demand — the production steady state)",
            AdapterDemand::Inactive,
        ),
        (
            "VO-on  (Incremental demand — an active AT client)",
            AdapterDemand::Incremental,
        ),
    ] {
        println!("── {label} ──");
        let mut medians = Vec::new();
        for scale in [1usize, 2, 4] {
            let r = probe(scale, demand);
            println!(
                "scale {scale}: {} blocks, {} chars, {} pages -> median {:.2}ms, p90 {:.2}ms",
                r.blocks, r.chars, r.pages, r.median_ms, r.p90_ms
            );
            assert!(r.pages > 10, "sanity: the document paginates at scale");
            medians.push(r.median_ms);
        }
        println!(
            "sweep ratios: 2x/1x = {:.2}, 4x/2x = {:.2} (flat ≈ 1.0; pre-fix these were ~2-2.8)",
            medians[1] / medians[0],
            medians[2] / medians[1]
        );
    }
}
