//! du-08 — **seeded random-walk smoke** over the whole `DevToolsRoot` window.
//!
//! OBSERVABLE (the genuine downstream survival of the live chrome under many hundred
//! pseudo-random input gestures driven through the PRODUCTION dispatch path, at
//! BOTH window sizes):
//!
//!  * **no panic** — every generated gesture (`click_at` / `drag` / `scroll_at`
//!    / `type_str` / `press_key` / workspace + overlay `chord` / `resize`) plus
//!    its settle runs inside `catch_unwind`; a panic is reported as the failing
//!    step (index + gesture) with a replayable seed, never silently swallowed.
//!  * **bounds finite** — after every step, every laid-out widget's solved
//!    bounds are finite (the corruption guard: a NaN/∞ origin or size from a
//!    degenerate resize/split is caught the step it appears).
//!  * **rail always visible** — after the walk (whatever workspace it landed on)
//!    the left rail still paints its `RAIL` graphite fill: the chrome's fixed
//!    frame survives every gesture.
//!  * **deterministic over a fixed seed** — two independent walks of the SAME
//!    seed on two fresh mounts produce the SAME per-step structural signature
//!    (the mounted-widget count after each step), so a failure reproduces.
//!
//! ── Why a local driver instead of `openapp_widgets_testkit::random_walk`
//! (hu-12) ────────────────────────────────────────────────────────────────────
//! The card names the hu-12 driver, but its per-step **convergence** invariant
//! (`tick_until_idle`) is INCOMPATIBLE with the single-window headless DevTools
//! mount: the mounted `DevToolsRoot` inspects `WindowId::MAIN`, which in this
//! shell IS itself, so the EventLog / recorder tail the window's OWN frames and
//! it repaints every frame forever — a self-inspection artifact the two-window
//! product avoids (ARCH §15.5) but the single harness cannot. Marking `MAIN` as
//! the DevTools window (`set_devtools_window_predicate`, the du-04 shim) stops
//! the self-inspection, but then the panes' own demand requests at `MAIN` trip a
//! `debug_assert!` ("a request targeted the DevTools window"). There is no
//! single-harness configuration in which the hu-12 convergence invariant holds
//! over a freely-driven DevTools window — so this smoke reuses hu-12's gesture
//! vocabulary + PRNG shape + production dispatch primitives, but settles each
//! step with a fixed `tick_n` (deterministic under the headless zero-clock) and
//! keeps the reachable invariants (no-panic / finite-bounds / rail-visible /
//! deterministic).
//!
//! ── du-11: the two-window replacement is BLOCKED by two concrete seams ───────
//! du-11 was to replace this self-inspecting mount with a harness hosting the
//! inspected app in `WindowId::MAIN` and `DevToolsRoot` in a SECOND window (how
//! `install_devtools` runs in production via `with_per_window_body`). It cannot
//! be built on the current `HeadlessHarness`, for two reasons re-derived here:
//!
//!   1. **The harness rasters only `WindowId::MAIN`.** Its owned `skia_safe`
//!      surface is bound to a single window at construction (`headless.rs`:
//!      `paint_one_frame`/`tick` draw `WindowId::MAIN` exclusively;
//!      `open_secondary_window`'s own doc: "the harness's owned surface is bound
//!      to a single window ... secondary windows do not paint"). The smoke reads
//!      the DevTools chrome's PIXELS (the RAIL fill) and drives gestures into the
//!      painted window, so `DevToolsRoot` MUST live in `MAIN` — it cannot sit in
//!      an unpainted secondary window.
//!   2. **Every pane hardcodes `WindowId::MAIN` as its inspection target.**
//!      `FaultPane::new` / `EnvironmentPane::new` / `AxTreePane` / the Frame +
//!      overlay panes all call `for_window(WindowId::MAIN)` with no public
//!      constructor to retarget (`window_widget.rs` builds them at `MAIN`). So
//!      even with `DevToolsRoot` in `MAIN` and the inspected app in a secondary
//!      window, the panes would still inspect `MAIN` (themselves) — the same
//!      self-inspection, not the two-window product.
//!
//! So the seeded driver stays, and this banner states plainly: the walk drives a
//! SELF-INSPECTING single-window mount. What that does NOT cover, versus the
//! product's two-window shape (ARCH §15.5): the cross-window inspection path
//! (panes reading a SEPARATE window's ring/AX snapshot), and the cheap-tick
//! steady state a non-self-inspecting DevTools window has (here every tick
//! re-rasters + republishes the AX tree because the window tails its own frames).
//! A true 2 000-step walk wants a harness that paints two windows; that is a
//! harness capability, flagged to the orchestrator, not this card's to build.
//!
//! NOTE (starvation invariant — RESOLVED by du-11 ruling): du-08 also listed
//! "every mounted pane's bounds ≥ `MIN_SPLIT_HEIGHT` OR the fallback `TabPanel`
//! is mounted". du-03 did NOT build a small-window `TabPanel` starvation fallback
//! (no such constant/fallback in `window_widget.rs`), and du-10 V3 instead pins
//! NO-OVERFLOW at 600×400 directly (`behav_du10_pane_polish` arm (c): every
//! pane's max_x/max_y ≤ the window content box) — the product accepts
//! PROPORTIONAL SHRINK, not a tab fallback. du-11 therefore DELETES the tab
//! invariant from the card (INDEX.md ruling), and this smoke keeps only the
//! reachable finite-bounds guard (a degenerate resize would produce ∞/NaN
//! geometry, caught the step it appears).
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken an assertion.
//! Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_devtools::{
    devtools_palette as dp, install_devtools_with, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Point, Size};
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::input_trace::InputTrace;
use openapp_platform::WindowId;
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

const OUTER_PADDING: f32 = 6.0;
const RAIL_WIDE: f32 = 168.0;
const RAIL_NARROW: f32 = 52.0;

/// Walk depth. The card names 2 000 steps; the headless harness rasters the full
/// DevTools chrome AND republishes the AX tree on EVERY tick for the 1000×650
/// Graphite chrome + its self-inspected data, so a 2 000-step walk is a
/// multi-minute test unfit for the suite. du-11 raises the depth to as many steps
/// as fit a 60 s scoped run (the card's ask). MEASURED per-step cost is dominated
/// by that self-inspection re-raster and is load-sensitive on the shared build
/// host: ~0.09 s/step in a quiet run, ~0.13–0.14 s/step under moderate build
/// contention (and spiking far higher under a full build burst — the two-window
/// harness the seam note calls for, with cheap non-self-inspecting ticks, is the
/// only real fix for that). At the typical ~0.13 s/step, **400 steps ≈ 52 s**,
/// the fullest depth that clears the 60 s budget in a normal scoped run while
/// keeping a genuine +33 % over du-08's suite-fitness cap of 300. When the module
/// runs its three walks in parallel the wide walk is the binding one; the small
/// walk + the 2×120 determinism walk are cheaper and finish inside its window. It
/// drives all five workspaces (~64 chord switches), both rail modes, resize
/// oscillation (~32 resizes), and every gesture kind dozens of times.
/// (Note this crate's feature world — `devtools,widget-body` — is NOT built by
/// the default `--workspace` gate, so this smoke runs only when the devtools
/// families are invoked explicitly; it is not on the hot default-suite path.)
const STEPS: u32 = 400;

/// Determinism replay depth (shorter — reproducibility does not need the full
/// stress depth).
const DET_STEPS: u32 = 120;

// ─── xorshift64* PRNG (hu-12's shape; no new dependency) ─────────────────────

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % u64::from(n.max(1))) as u32
    }
    fn f32_in(&mut self, lo: f32, hi: f32) -> f32 {
        let t = (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32;
        lo + (hi - lo) * t
    }
}

// ─── Mount ──────────────────────────────────────────────────────────────────

fn mount(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // w6-05b2-i finding — the trace ring is PROCESS-GLOBAL and is the
    // EventLog's model; since a list's rows are mounted nodes, its row count is
    // part of the structural signature. A second walk mounted over the first
    // walk's ring showed 34 rows where the first showed 32 (signature 95/99
    // swapped at steps 3–4). Each mount starts from the SAME (empty) ring.
    openapp_devtools::current_subscriber_handle()
        .expect("devtools subscriber installed")
        .lock()
        .expect("subscriber lock")
        .clear();
    // Run WITHOUT the devtools-window predicate: the panes inspect MAIN (their
    // hardcoded target in the single-window shell) and marking MAIN devtools
    // would `debug_assert!` on their own demand requests. Self-inspection
    // repaints continuously, which is why this smoke settles with `tick_n`, not
    // `tick_until_idle` (see the module banner).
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
    // Pin timed animations so the gesture stream is the only source of change.
    h.env().set_reduce_motion(true);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

// ─── One generated gesture ──────────────────────────────────────────────────

/// Apply one seeded gesture through the production dispatch path + settle a
/// FIXED single frame. Returns a short label (for the panic report). The window's
/// live size is passed so clicks + resizes stay proportional to it.
fn step(h: &mut HeadlessHarness<WidgetApp>, rng: &mut Rng, win: Size) -> String {
    // Weighted kind pick — heavy on click (hit-tests the whole chrome) and the
    // workspace chord (exercises all five workspaces), the rest thinner.
    let k = rng.below(100);
    if k < 34 {
        let x = rng.f32_in(0.0, win.width);
        let y = rng.f32_in(0.0, win.height);
        let _ = h.click_at(Point::new(x, y));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        format!("click({x:.0},{y:.0})")
    } else if k < 50 {
        // Workspace select: Cmd+Alt+1..5.
        let d = rng.below(5) + 1;
        let _ = h.chord(
            Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            Key::Character(d.to_string()),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        format!("workspace(cmd+ctrl+{d})")
    } else if k < 62 {
        let fx = rng.f32_in(0.0, win.width);
        let fy = rng.f32_in(0.0, win.height);
        let tx = rng.f32_in(0.0, win.width);
        let ty = rng.f32_in(0.0, win.height);
        let _ = h.drag(Point::new(fx, fy), Point::new(tx, ty), 3);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        "drag".to_string()
    } else if k < 74 {
        let x = rng.f32_in(0.0, win.width);
        let y = rng.f32_in(0.0, win.height);
        let dy = rng.f32_in(-80.0, 80.0);
        let _ = h.scroll_at(Point::new(x, y), 0.0, dy);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        "scroll".to_string()
    } else if k < 84 {
        let nav = [
            Key::Tab,
            Key::Enter,
            Key::Escape,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ];
        let key = nav[rng.below(nav.len() as u32) as usize].clone();
        let _ = h.press_key(key.clone());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        format!("press({key:?})")
    } else if k < 92 {
        let s: String = (0..3)
            .map(|_| (b'a' + (rng.below(26) as u8)) as char)
            .collect();
        h.type_str(&s);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        format!("type({s})")
    } else {
        // ±20% resize around the INITIAL size (oscillates, never runs away).
        let w = (win.width * rng.f32_in(0.8, 1.2)).max(64.0);
        let hh = (win.height * rng.f32_in(0.8, 1.2)).max(64.0);
        h.resize(Size {
            width: w,
            height: hh,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        format!("resize({w:.0}x{hh:.0})")
    }
}

/// After a step, every laid-out widget's bounds must be finite (the corruption
/// guard). Returns the count of laid-out widgets OUTSIDE the rows of
/// SELF-INSPECTING models (the structural signature the determinism witness
/// compares), and asserts every mounted list row in the window is one of those.
///
/// w6-05b2-i — a list's data rows (`ItemRow` subtrees) are mounted nodes. The
/// rows of a self-inspecting model — the EventLog's and the Signal Backtrace's,
/// whose model is the trace ring — follow this shell's OWN runtime traces.
/// Their volume follows the process's history, not the seed: with the ring
/// cleared per mount, the second walk's ring already differs from the first's
/// at step 54 (`layout::commit` 1912 vs 1909, `signal::unsubscribe` 201 vs 174,
/// `signal::set` 224 vs 219 — the first walk's caches and teardown), and at
/// step 57 the EventLog mounted one row more (74 vs 72). The data rows are
/// excluded by their class — rows of self-inspecting models; in this shell
/// every list is one, and the guard below goes red when a list whose model is
/// not runtime-derived appears (its rows stay in the signature: count its host
/// here only if its model IS runtime-derived).
fn assert_finite_bounds(h: &HeadlessHarness<WidgetApp>, step_ix: u32, gesture: &str) -> usize {
    let mut rows = self_inspecting_rows(h);
    let mut every_row = rows_under(h, &["ItemRow"]);
    // A list keeps rows it scrolled past (or a pane it left) in the arena with
    // their last bounds, reachable from no root; how many it parks follows the
    // process's history, like the rows themselves. A parked row whose content is
    // a self-inspecting row type is one of those rows; any other parked row is
    // a stray the guard below names.
    let bounds = h.annotations().bounds;
    if let Some(runtime) = h.app().runtime(WindowId::MAIN) {
        let arena = runtime.arena();
        let basename = |id| {
            arena.get(id).map(|w| {
                w.type_name()
                    .rsplit("::")
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
        };
        for (id, _) in &bounds {
            if rows.contains(id) || basename(*id).as_deref() != Some("ItemRow") {
                continue;
            }
            let mut subtree = std::collections::HashSet::new();
            let mut stack = vec![*id];
            while let Some(node) = stack.pop() {
                if subtree.insert(node) {
                    arena.structural_children(node, &mut stack);
                }
            }
            let self_inspecting = subtree.iter().any(|node| {
                matches!(
                    basename(*node).as_deref(),
                    Some(SELF_INSPECTING_ROW_TEXT_0 | SELF_INSPECTING_ROW_TEXT_1)
                )
            });
            if self_inspecting {
                rows.extend(subtree);
            } else {
                every_row.extend(subtree);
            }
        }
    }
    let stray: Vec<_> = every_row.difference(&rows).collect();
    assert!(
        stray.is_empty(),
        "[du-08 smoke] step {step_ix} ({gesture}): {} mounted list-row node(s) outside the \
         self-inspecting panes ({SELF_INSPECTING:?}) — a list with a non-runtime model appeared; \
         its rows belong in the structural signature, so name its host here only if its model \
         is runtime-derived",
        stray.len()
    );
    for (id, r) in &bounds {
        let finite = r.origin.x.is_finite()
            && r.origin.y.is_finite()
            && r.size.width.is_finite()
            && r.size.height.is_finite();
        assert!(
            finite,
            "[du-08 smoke] step {step_ix} ({gesture}): widget {id:?} reports a NON-FINITE \
             bound {r:?} — a degenerate layout produced ∞/NaN geometry."
        );
    }
    bounds.iter().filter(|(id, _)| !rows.contains(id)).count()
}

/// The panes whose list model is the trace ring (self-inspecting models).
const SELF_INSPECTING: [&str; 2] = ["EventLogPane", "SignalBacktracePane"];
/// The row content those panes mount (how a parked row names its pane).
const SELF_INSPECTING_ROW_TEXT_0: &str = "EventLogRowText";
const SELF_INSPECTING_ROW_TEXT_1: &str = "SignalBacktraceRowText";

/// Every node inside a mounted list row (`ItemRow` and its subtree) under the
/// self-inspecting panes.
fn self_inspecting_rows(
    h: &HeadlessHarness<WidgetApp>,
) -> std::collections::HashSet<openapp_geo::WidgetId> {
    let mut out = std::collections::HashSet::new();
    let Some(runtime) = h.app().runtime(WindowId::MAIN) else {
        return out;
    };
    for pane in SELF_INSPECTING {
        for root in runtime.find(openapp_platform::query::Query::type_name(pane)) {
            let mut stack = vec![root];
            let mut in_row = std::collections::HashSet::new();
            while let Some(id) = stack.pop() {
                let row = in_row.contains(&id)
                    || runtime
                        .arena()
                        .get(id)
                        .is_some_and(|w| w.type_name() == "ItemRow");
                let mut kids = Vec::new();
                runtime.arena().structural_children(id, &mut kids);
                if row {
                    out.insert(id);
                    in_row.extend(kids.iter().copied());
                }
                stack.extend(kids);
            }
        }
    }
    out
}

/// Every node inside a mounted list row (`ItemRow` and its subtree) in the window.
fn rows_under(
    h: &HeadlessHarness<WidgetApp>,
    row_types: &[&str],
) -> std::collections::HashSet<openapp_geo::WidgetId> {
    let mut out = std::collections::HashSet::new();
    let Some(runtime) = h.app().runtime(WindowId::MAIN) else {
        return out;
    };
    let mut stack: Vec<_> = row_types
        .iter()
        .flat_map(|t| runtime.find(openapp_platform::query::Query::type_name(t)))
        .collect();
    while let Some(id) = stack.pop() {
        if out.insert(id) {
            runtime.arena().structural_children(id, &mut stack);
        }
    }
    out
}

/// Drive `steps` seeded gestures over a fresh mount at `win`, returning the
/// per-step mounted-widget-count signature. Each step + its checks run inside
/// `catch_unwind`; a panic fails the test naming the step + gesture.
fn walk(win: Size, seed: u64, steps: u32) -> Vec<usize> {
    let mut h = mount(win);
    let mut rng = Rng::new(seed);
    let mut signature = Vec::with_capacity(steps as usize);
    for ix in 0..steps {
        let live = h.size();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let gesture = step(&mut h, &mut rng, live);
            let count = assert_finite_bounds(&h, ix, &gesture);
            (gesture, count)
        }));
        match outcome {
            Ok((_gesture, count)) => signature.push(count),
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("(non-string panic payload)");
                panic!(
                    "[du-08 smoke] the {}×{} walk (seed {seed:#x}) PANICKED at step {ix}: {msg}",
                    win.width as i32, win.height as i32
                );
            }
        }
    }
    // Restore the base size, settle, and confirm the rail frame survived.
    h.resize(win);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_rail_visible(&mut h, win);
    // Clean up: a random click may have armed Record (the Input REC toggle),
    // and `recording()` / `replay_status()` are PROCESS-GLOBAL bridge state that
    // outlives this harness — a leftover armed recorder poisons du-07's
    // record-chip witness (it captures 0 steps). Disarm + clear the replay pump
    // through the bridge and drain the requests while `h` is still alive to apply
    // them (mirrors du-07's `reset`).
    devtools_bridge::request(InspectRequest::Record {
        window: WindowId::MAIN,
        start: None,
    });
    devtools_bridge::request(InspectRequest::Replay {
        window: WindowId::MAIN,
        trace: InputTrace {
            window: win,
            scale: 1.0,
            steps: Vec::new(),
        },
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    signature
}

/// Assert the left rail still paints its `RAIL` graphite fill.
fn assert_rail_visible(h: &mut HeadlessHarness<WidgetApp>, size: Size) {
    let rail_w = if size.width < 768.0 {
        RAIL_NARROW
    } else {
        RAIL_WIDE
    };
    let x = OUTER_PADDING + rail_w * 0.5;
    let near = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs() <= 10;
    let mut found = false;
    let mut y = size.height * 0.5;
    while y < size.height - 8.0 {
        let px = h.pixel_at_logical(x, y);
        if near(px[0], dp::RAIL.r()) && near(px[1], dp::RAIL.g()) && near(px[2], dp::RAIL.b()) {
            found = true;
            break;
        }
        y += 4.0;
    }
    assert!(
        found,
        "[du-08 smoke] after the {}×{} walk the left rail must still paint its RAIL fill \
         (the chrome's fixed frame survives every gesture); none found in the rail column",
        size.width as i32, size.height as i32
    );
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[test]
fn devtools_window_survives_long_walk_wide() {
    on_main(|| {
        let _ = walk(WIN_WIDE, 0xD00D_0801u64, STEPS);
    });
}

#[test]
fn devtools_window_survives_long_walk_small() {
    on_main(|| {
        let _ = walk(WIN_SMALL, 0xD00D_0802u64, STEPS);
    });
}

/// Determinism: the SAME seed on two fresh mounts yields the SAME per-step
/// mounted-widget-count signature (robust to wall-clock text like a recording
/// trace filename). A short walk suffices to pin reproducibility.
#[test]
fn walk_is_deterministic_over_a_fixed_seed() {
    on_main(|| {
        const SEED: u64 = 0x5EED_D008u64;
        let a = walk(WIN_WIDE, SEED, DET_STEPS);
        let b = walk(WIN_WIDE, SEED, DET_STEPS);
        assert_eq!(
            a, b,
            "[du-08 smoke] a fixed seed must reproduce the SAME per-step structural \
             signature across two independent mounts (deterministic replay)"
        );
    });
}
