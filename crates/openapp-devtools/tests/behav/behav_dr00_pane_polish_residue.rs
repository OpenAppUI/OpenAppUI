//! dr-00 — **pane-polish residue**: the V2/V5 + V1/V3 leftovers the du-11
//! blessed goldens still show, pinned as pixel / geometry INVARIANTS (which
//! token paints where, and which rects stay disjoint — never a derived pixel
//! coordinate).
//!
//! du-10 introduced the elision kit + the V5 colour/tiling fix, but three
//! panes never routed their rows through it, the Signal-Graph edge connector is
//! still a filled BOUNDING-BOX rect (a pale wash over the labels, not a thin
//! line), the Signal-Graph node labels are hard-clipped at the chip edge with
//! no ellipsis, and the HitTest header title still runs under its overlay chip.
//!
//! OBSERVABLES (each RED for the genuine downstream reason on the CURRENT
//! production pixels, GREEN once the card's wiring lands):
//!
//!  * **(a) V2 — the three Performance panes elide their rows.** In the live
//!    Performance workspace, the rightmost 6 px of DirtyDiff / RepaintChain /
//!    SignalBacktrace's card carries NO text glyph (an over-wide row is elided,
//!    not hard-cut at the card edge). SignalBacktrace's `crates/…/scroll_rows.rs
//!    — Size {…` paths make this RED today.
//!  * **(b) V3 — the HitTest Replay hint/rows elide.** In the live Input
//!    workspace, the rightmost 6 px of the HitTestReplay card carries no glyph
//!    (the "(no pointer dispatches captured yet — try clicking …)" hint no
//!    longer runs off the window's right edge).
//!  * **(c) V5a — Signal-Graph node labels elide within their chip.** Every
//!    painted node's rightmost interior 6 px carries no label glyph — the label
//!    is width-elided to the node's own chip, not clipped mid-word at the chip
//!    edge.
//!  * **(d) V5b — Signal-Graph edges are thin lines.** A connector between two
//!    nodes paints only along its start→end axis: points perpendicular-offset
//!    from the connector midpoint (off the line, over the pane surface) carry
//!    NO pale connector fill. The pre-fix filled-bounding-box connector washes
//!    those points → RED. Driven by a deterministic inspected fixture (w5-68
//!    (e)): exactly the three edges of an A→B→C chain under one emitter span,
//!    and a negative control (separate spans → no edge).
//!  * **(e) V1 — the HitTest title stays clear of the overlay chip.** In the
//!    live Input workspace the rightmost title glyph left of the chip stops a
//!    gap short of the chip's left edge (the title elides through the kit's
//!    action slot instead of running under the chip).
//!  * **(f) dumps** — all five workspaces at both sizes to
//!    `OPENAPP_DUMP_DIR/devtools/dr-00/` (the one dump policy), looked at + described in the maker's
//!    result.
//!
//! AP#18: reverting the SignalBacktrace/HitTestReplay row elision, the
//! Signal-Graph label elision, the thin-line edge connector, or the HitTest
//! header action slot — keeping this witness — re-REDs the matching arm.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-retire/INDEX.md (card dr-00).

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::any::Any;

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, DevToolsRoot, SignalGraphPaneWidget,
};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_INSPECTED: Size = Size {
    width: 400.0,
    height: 300.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// The pane card's outer margin (mirrors `chrome_fallback::PANE_CARD_MARGIN`):
/// the card's right edge sits this far inside the laid-out pane bounds.
const CARD_MARGIN: f32 = 4.0;

// ─── Live DevToolsRoot mount (du-10's seam recipe) ──────────────────────────

fn mount(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_widget::clear_devtools_window_predicate();
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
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
    h
}

fn cmd_alt(digit: &str) -> (Key, Modifiers) {
    (
        Key::Character(digit.to_string()),
        Modifiers::NONE
            .with_cmd(true)
            .with_alt(true)
            .with_accelerator(true),
    )
}

fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(root));
    let _ = h.tick();
}

fn select_workspace(h: &mut HeadlessHarness<WidgetApp>, digit: &str) {
    focus_root(h);
    let (k, m) = cmd_alt(digit);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: m,
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Bounds of the first mounted pane of type `ty` (from the paint annotations).
fn pane_rect(h: &HeadlessHarness<WidgetApp>, ty: &str) -> Option<Rect> {
    let bounds: std::collections::HashMap<WidgetId, Rect> =
        h.annotations().bounds.into_iter().collect();
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.find(openapp_platform::query::Query::type_name(ty))
        .into_iter()
        .find_map(|id| bounds.get(&id).copied())
}

// ─── Pixel predicates ───────────────────────────────────────────────────────

/// A SOLID text glyph pixel: near-white (min channel high). Excludes the
/// SURFACE / SURFACE_ELEVATED fills, the light-grey card BORDER + connector
/// washes (all min-channel < 150) and the dark ground.
fn is_text_glyph(px: [u8; 4]) -> bool {
    px[0].min(px[1]).min(px[2]) > 150
}

/// A connector-wash pixel on otherwise empty graph background. One
/// HAIRLINE_STRONG layer is mid-grey; overlapping erroneous bounding boxes
/// can approach white, so brightness has no upper cutoff. Callers exclude
/// every node, legitimate edge axis, and non-graph viewport region.
fn is_connector_wash(px: [u8; 4]) -> bool {
    let mn = px[0].min(px[1]).min(px[2]);
    mn > 70
}

/// Count the SOLID glyph pixels inside the rightmost `probe`-px column of the
/// card `pane`'s content, skipping the top `header_skip` px (the header band).
fn glyphs_in_right_column(
    h: &mut HeadlessHarness<WidgetApp>,
    pane: Rect,
    header_skip: f32,
    probe: f32,
) -> u32 {
    let card_right = pane.origin.x + pane.size.width - CARD_MARGIN;
    let x0 = (card_right - probe).floor() as i32;
    let x1 = card_right.floor() as i32;
    let y0 = (pane.origin.y + header_skip).floor() as i32;
    let y1 = (pane.origin.y + pane.size.height - CARD_MARGIN - 1.0).floor() as i32;
    let mut n = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            if is_text_glyph(h.pixel_at_logical(x as f32 + 0.5, y as f32 + 0.5)) {
                n += 1;
            }
        }
    }
    n
}

// ════════════════════════════════════════════════════════════════════════
//  (a) V2 — DirtyDiff / RepaintChain / SignalBacktrace rows elide to the card
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dr00_performance_pane_rows_elide_to_card() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        select_workspace(&mut h, "1"); // Performance
        for ty in [
            "DirtyDiffPaneWidget",
            "RepaintChainPaneWidget",
            "SignalBacktracePane",
        ] {
            let pane =
                pane_rect(&h, ty).unwrap_or_else(|| panic!("dr-00 (a): pane {ty} must be mounted"));
            // Skip the header band (28 px card-inset + a couple px slack).
            let n = glyphs_in_right_column(&mut h, pane, 34.0, 6.0);
            assert_eq!(
                n, 0,
                "[dr-00 V2] pane {ty}: {n} text-glyph px in the rightmost 6 px of the \
                 card — an over-wide row runs off the card instead of eliding to it"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (b) V3 — HitTest Replay hint / rows elide to the card
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dr00_hit_test_replay_rows_elide_to_card() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        select_workspace(&mut h, "3"); // Input
        let pane = pane_rect(&h, "HitTestReplayPaneWidget")
            .expect("dr-00 (b): HitTestReplayPaneWidget must be mounted");
        let n = glyphs_in_right_column(&mut h, pane, 34.0, 6.0);
        assert_eq!(
            n, 0,
            "[dr-00 V3] HitTestReplay: {n} text-glyph px in the rightmost 6 px of the \
             card — the hint/rows run off the card instead of eliding to it"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (c) V5a — Signal-Graph node labels elide within their chip
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dr00_signal_graph_labels_elide_within_chip() {
    on_main(|| {
        // The elision pixel pin runs over four actual subject readers.
        let (mut h, _subject, _, _) = mount_signals_beside_inspected(false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rt = h.app().runtime(h.window_id()).expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name(
                "SignalGraphPaneWidget",
            ))
            .first()
            .expect("dr-00 (c): the Signals workspace mounts a SignalGraphPaneWidget");
        let (nodes, viewport) = {
            let arena = rt.arena();
            let pane = (arena.get(id).expect("pane id resolves") as &dyn Any)
                .downcast_ref::<SignalGraphPaneWidget>()
                .expect("the Signals pane IS a SignalGraphPaneWidget");
            (pane.painted_nodes(), pane.painted_viewport())
        };
        assert!(
            !nodes.is_empty(),
            "[dr-00 V5a] the self-inspecting Signals workspace must paint graph nodes"
        );

        // For each node wide enough to hold a label, its rightmost interior 6 px
        // (inset past the 4 px corner radius) must carry NO label glyph.
        const CORNER_INSET: f32 = 5.0;
        let mut offenders = 0u32;
        let mut visible_nodes = 0;
        for n in &nodes {
            let r = n.rect;
            // Offscreen records are scrollable content, not pixels in this frame.
            if r.origin.y < viewport.origin.y
                || r.origin.y + r.size.height > viewport.origin.y + viewport.size.height
            {
                continue;
            }
            visible_nodes += 1;
            // A chip narrower than the pane's label box shows no label, so the
            // floor is the pane's own label-box minimum.
            if r.size.width < openapp_devtools::signal_graph_label_box_min_width_for_test()
                || r.size.height < 12.0
            {
                continue;
            }
            let x1 = (r.origin.x + r.size.width - CORNER_INSET).floor() as i32;
            let x0 = x1 - 6;
            let y0 = (r.origin.y + CORNER_INSET).floor() as i32;
            let y1 = (r.origin.y + r.size.height - CORNER_INSET).floor() as i32;
            for y in y0..y1 {
                for x in x0..x1 {
                    if is_text_glyph(h.pixel_at_logical(x as f32 + 0.5, y as f32 + 0.5)) {
                        offenders += 1;
                    }
                }
            }
        }
        assert!(visible_nodes > 0, "must probe real visible node pixels");
        assert_eq!(
            offenders, 0,
            "[dr-00 V5a] {offenders} label-glyph px in the rightmost interior 6 px of \
             the graph node chips — labels are hard-clipped at the chip edge instead \
             of width-elided (ellipsis) to the chip"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (d) V5b — Signal-Graph edge connectors are thin lines, not filled bboxes
// ════════════════════════════════════════════════════════════════════════

/// Distance from point `p` to the segment `a→b`.
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py) = p;
    let (ax, ay) = a;
    let (bx, by) = b;
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    if len2 <= f32::EPSILON {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// The DevTools window's own identity (card `w5-68`): built as this window
/// beside the inspected `MAIN`, its own frames never reach the ring the Signals
/// graph reads (the DevTools-window predicate drops them).
const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

/// The inspected app of the graph witnesses: it owns four signals and paints
/// a label. The witness drives their WRITES itself, so the ring holds exactly
/// the chain it designs.
fn inspected_with_signals(
    chain: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    [openapp_signals::Signal<u32>; 4],
    [u64; 4],
) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let saved = slot.clone();
    let app = WidgetApp::new_once(move || {
        let signals: [openapp_signals::Signal<u32>; 4] =
            std::array::from_fn(|_| openapp_signals::Signal::new(0));
        let readers = if chain {
            let a = signals[1].clone();
            let b = openapp_signals::derived(move || a.get() + 1);
            let a = signals[1].clone();
            let input = b.clone();
            let c = openapp_signals::derived(move || a.get() + input.get());
            vec![signals[0].read_only(), signals[1].read_only(), b, c]
        } else {
            signals.iter().map(|signal| signal.read_only()).collect()
        };
        let ids = std::array::from_fn(|index| readers[index].id().as_u64());
        *saved.borrow_mut() = Some((signals, ids));
        WidgetApp::root(common::SignalReaderFixture(readers))
    });
    let (signals, ids) = slot.borrow_mut().take().unwrap();
    let mut hi = openapp_widgets_testkit::MountSpec::new(WIN_INSPECTED)
        .unpainted()
        .install(app);
    // Two headless Apps represent two real windows in this historical fixture.
    // Route the same public request to the actual subject App explicitly.
    openapp_widget::devtools_bridge::request(
        openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
            window: hi.window_id(),
            enabled: true,
        },
    );
    for _ in 0..2 {
        let _ = hi.tick();
    }
    (hi, signals, ids)
}

/// Mount DevTools as its OWN window, switch to the Signals workspace, and
/// return it with the inspected app. The ring is cleared last, so it holds
/// only what the witness writes next.
fn mount_signals_beside_inspected(
    chain: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    HeadlessHarness<WidgetApp>,
    [openapp_signals::Signal<u32>; 4],
    [u64; 4],
) {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_text::install_default_text_model_registry_factory();
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut hd = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN_WIDE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    let window = hd.window_id();
    let root = hd
        .app()
        .runtime(window)
        .expect("runtime")
        .root()
        .expect("root");
    hd.app_mut()
        .runtime_mut(window)
        .expect("runtime")
        .set_focus(Some(root));
    let _ = hd.tick();
    let _ = hd.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("2".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    let (hi, signals, ids) = inspected_with_signals(chain);
    openapp_devtools::current_subscriber_handle()
        .expect("DevTools installed")
        .lock()
        .expect("subscriber")
        .clear();
    (hd, hi, signals, ids)
}

/// The ring's `signal::set` records in order, as `(signal id, parent span)`.
fn ring_writes() -> Vec<(u64, Option<openapp_trace::SpanId>)> {
    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .filter(|r| r.kind == openapp_trace::TraceKind::Event && r.name == "signal::set")
            .map(|r| {
                let id = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| match (k.as_str(), v) {
                        ("signal", openapp_trace::OwnedFieldValue::U64(n)) => Some(*n),
                        _ => None,
                    })
                    .expect("a signal::set carries its signal id");
                (id, r.parent)
            })
            .collect()
    })
    .expect("DevTools installed")
}

/// The Signals pane's painted edges, nodes and viz box after `hd` repaints.
fn painted_graph(
    hd: &mut HeadlessHarness<WidgetApp>,
) -> (
    Vec<openapp_devtools::PaintedSignalEdge>,
    Vec<openapp_devtools::PaintedSignalNode>,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    {
        let __w606_frame_count: u64 = 3;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    let window = hd.window_id();
    let rt = hd.app().runtime(window).expect("runtime");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(
            "SignalGraphPaneWidget",
        ))
        .first()
        .expect("dr-00 (d): the Signals workspace shows a SignalGraphPaneWidget");
    // This fixture mounts the stock shell without transform/scroll wrappers;
    // require its actual translation-only native mapping to be identity before
    // sampling recorded committed edge coordinates as raster positions.
    let committed = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(node, _)| *node == id)
        .expect("published graph allocation")
        .1;
    let native = rt
        .native_allocation_for_test(id)
        .expect("actual graph native allocation");
    assert_eq!(
        (
            native.origin.x,
            native.origin.y,
            native.size.width,
            native.size.height
        ),
        (
            committed.origin.x,
            committed.origin.y,
            committed.size.width,
            committed.size.height
        ),
        "stock graph fixture must retain identity native placement"
    );
    let arena = rt.arena();
    let pane = (arena.get(id).expect("pane id resolves") as &dyn Any)
        .downcast_ref::<SignalGraphPaneWidget>()
        .expect("the Signals pane IS a SignalGraphPaneWidget");
    (
        pane.painted_edges(),
        pane.painted_nodes(),
        pane.painted_viewport(),
    )
}

/// **(d) V5b, re-pointed (w5-68 (e)).** The graph is driven by a DETERMINISTIC
/// inspected fixture, not by the DevTools window's own write volume (the old
/// witness counted a self-inspecting window's writes and passed at exactly its
/// probe threshold). An unrelated write N in its own span, then the chain
/// A → B → C written under ONE emitter span: the graph draws exactly the three
/// causal edges A→B, A→C, B→C (earlier-written → later under a shared
/// emitter), none touching N — and every connector is a thin line: points
/// perpendicular to it, inside its bounding box, carry no connector wash.
/// N shares column 0 with A, so A's connectors are diagonal (the probes have a
/// bounding box to land in).
#[test]
fn dr00_signal_graph_edges_are_thin_lines() {
    on_main(|| {
        let (mut hd, mut hi, [n, a, b, c], owner_ids) = mount_signals_beside_inspected(true);
        {
            let span = openapp_trace::span_enter!("dr00::unrelated");
            n.set(1);
            openapp_trace::span_exit!(span);
        }
        {
            let span = openapp_trace::span_enter!("dr00::chain");
            a.set(1);
            b.set(2);
            c.set(3);
            openapp_trace::span_exit!(span);
        }
        let writes = ring_writes();
        assert_eq!(
            writes.len(),
            4,
            "the ring holds exactly the fixture's writes: {writes:?}"
        );
        // The four-write trace precondition stays; the actual reader ids
        // pin three declared subscriptions and exclude the two unowned
        // writes.
        let [idn, ida, idb, idc] = owner_ids;
        {
            let __w606_frame_count: u64 = 1;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        let (edges, nodes, viewport) = painted_graph(&mut hd);
        let mut pairs: Vec<(u64, u64)> = edges
            .iter()
            .map(|e| (e.from_signal_id, e.to_signal_id))
            .collect();
        pairs.sort_unstable();
        let mut want = vec![(ida, idb), (ida, idc), (idb, idc)];
        want.sort_unstable();
        assert_eq!(
            pairs, want,
            "[dr-00 V5b] the chain A→B→C under one emitter span draws exactly its three \
             causal edges, none touching the unrelated write {idn}"
        );

        let inside_a_node = |x: f32, y: f32| {
            nodes.iter().any(|n| {
                x >= n.rect.origin.x
                    && x < n.rect.origin.x + n.rect.size.width
                    && y >= n.rect.origin.y
                    && y < n.rect.origin.y + n.rect.size.height
            })
        };

        let mut tested = 0u32;
        let mut wash_px = 0u32;
        for e in &edges {
            let a = (e.start.x, e.start.y);
            let b = (e.end.x, e.end.y);
            let dx = (b.0 - a.0).abs();
            let dy = (b.1 - a.1).abs();
            // Only diagonal connectors with room for an off-line probe.
            if dx < 40.0 || dy < 40.0 {
                continue;
            }
            let len = (dx * dx + dy * dy).sqrt();
            let (mx, my) = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
            // Unit perpendicular to the connector axis.
            let (nx, ny) = (-(b.1 - a.1) / len, (b.0 - a.0) / len);
            for sign in [-1.0f32, 1.0] {
                for off in [10.0f32, 18.0, 26.0] {
                    let sx = mx + sign * nx * off;
                    let sy = my + sign * ny * off;
                    // Probe the actual sampled pixel, inside the visible graph
                    // and clear of every node and every legitimate connector.
                    // Dense scrolling graphs retain offscreen geometry, and
                    // another real edge may cross this edge's off-axis point.
                    let (sx, sy) = (sx + 0.5, sy + 0.5);
                    let visible = sx >= viewport.origin.x + 6.0
                        && sx < viewport.origin.x + viewport.size.width - 10.0
                        && sy >= viewport.origin.y + 6.0
                        && sy < viewport.origin.y + viewport.size.height - 6.0;
                    let nearest_axis = edges
                        .iter()
                        .map(|other| {
                            dist_to_segment(
                                (sx, sy),
                                (other.start.x, other.start.y),
                                (other.end.x, other.end.y),
                            )
                        })
                        .fold(f32::INFINITY, f32::min);
                    if !visible || nearest_axis < 6.0 || inside_a_node(sx, sy) {
                        continue;
                    }
                    // Stay within the original connector's bounding box so
                    // restoring the old filled-box renderer must hit this pixel.
                    if sx <= a.0.min(b.0) + 2.0
                        || sx >= a.0.max(b.0) - 2.0
                        || sy <= a.1.min(b.1) + 2.0
                        || sy >= a.1.max(b.1) - 2.0
                    {
                        continue;
                    }
                    tested += 1;
                    if is_connector_wash(hd.pixel_at_logical(sx, sy)) {
                        wash_px += 1;
                    }
                }
            }
        }
        assert!(
            tested >= 6,
            "[dr-00 V5b] the fixture's diagonal connectors must offer ≥6 off-axis probes \
             inside their bounding boxes; observed {tested}"
        );
        assert_eq!(
            wash_px, 0,
            "[dr-00 V5b] {wash_px} pale connector-wash px OFF the connector axis — the \
             edge connector is a filled BOUNDING-BOX rect, not a thin start→end line"
        );
    });
}

/// **Negative control:** writes with NO shared emitter span (each in its own
/// span) draw NO edge — the edges above come from the shared span, not from
/// adjacency in the ring.
#[test]
fn dr00_signal_graph_draws_no_edge_between_unrelated_writes() {
    on_main(|| {
        let (mut hd, mut hi, [n, a, b, _], owner_ids) = mount_signals_beside_inspected(false);
        for (signal, value) in [(&n, 1u32), (&a, 2), (&b, 3)] {
            let span = openapp_trace::span_enter!("dr00::separate");
            signal.set(value);
            openapp_trace::span_exit!(span);
        }
        assert_eq!(
            ring_writes().len(),
            3,
            "the ring holds exactly the three writes"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        let (edges, nodes, _) = painted_graph(&mut hd);
        // Actual readers include the declared, still-unwritten fourth input,
        // with an honest zero count.
        assert_eq!(
            nodes
                .iter()
                .map(|node| node.signal_id)
                .collect::<std::collections::BTreeSet<_>>(),
            owner_ids.into_iter().collect(),
            "all four actual readers are present"
        );
        assert!(
            edges.is_empty(),
            "writes in separate emitter spans must draw no edge: {:?}",
            edges
                .iter()
                .map(|e| (e.from_signal_id, e.to_signal_id))
                .collect::<Vec<_>>()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (e) V1 — the HitTest title stays clear of its overlay chip
// ════════════════════════════════════════════════════════════════════════

/// The overlay chip's left edge (mirrors `hit_test::compute_hit_test_toggle_chip_rect`).
const HIT_TEST_CHIP_WIDTH: f32 = 150.0;
const HIT_TEST_PADDING: f32 = 8.0;

#[test]
fn dr00_hit_test_title_clear_of_chip() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        select_workspace(&mut h, "3"); // Input
        let pane = pane_rect(&h, "HitTestPaneWidget")
            .expect("dr-00 (e): HitTestPaneWidget must be mounted");
        let chip_left = pane.origin.x + pane.size.width - HIT_TEST_CHIP_WIDTH - HIT_TEST_PADDING;

        // Rightmost title-glyph x in the header band, scanning ONLY left of the
        // chip (the chip's own label lives at chip_left + 8, outside this zone).
        let band_top = (pane.origin.y + CARD_MARGIN + 2.0).floor() as i32;
        let band_bot = (pane.origin.y + CARD_MARGIN + 24.0).floor() as i32;
        let x0 = (pane.origin.x + CARD_MARGIN + 2.0).floor() as i32;
        let x1 = chip_left.floor() as i32;
        let mut rightmost: Option<i32> = None;
        for x in x0..x1 {
            for y in band_top..band_bot {
                if is_text_glyph(h.pixel_at_logical(x as f32 + 0.5, y as f32 + 0.5)) {
                    rightmost = Some(rightmost.map_or(x, |r| r.max(x)));
                }
            }
        }
        let rightmost = rightmost.expect("dr-00 (e): the HitTest title must render some glyph");
        assert!(
            (rightmost as f32) <= chip_left - 6.0,
            "[dr-00 V1] the HitTest title's rightmost glyph x={rightmost} reaches the chip \
             left edge {chip_left:.1} — the title runs under the overlay chip instead of \
             eliding through the kit's action slot"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (f) dumps — every workspace at both sizes, looked at by the maker
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dr00_dump_all_workspaces() {
    on_main(|| {
        for (size, tag) in [(WIN_WIDE, "1000x650"), (WIN_SMALL, "600x400")] {
            let mut h = mount(size);
            for (name, digit) in [
                ("performance", "1"),
                ("signals", "2"),
                ("input", "3"),
                ("environment", "4"),
                ("accessibility", "5"),
            ] {
                select_workspace(&mut h, digit);
                openapp_widgets_testkit::dump(&mut h, &format!("devtools/dr-00/{name}_{tag}"))
                    .expect("scenario dump");
            }
        }
    });
}
