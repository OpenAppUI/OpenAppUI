//! seam_p7_present_trace_records_backend.rs
//!
//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — EXPECTED TO FAIL until phase7 card E3 (p7-NN-B)    ║
//! ║  (backend election + GPU-init-failure fallback + the present-trace).  ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! ## Entry / card
//!
//! Phase 7 — Metal GPU Backend (default-on). Entry **E3** (ENTRIES.md:128–143):
//! *Backend election + GPU-init-failure fallback (+ the default flip + doc
//! amendment)*. The band-aid-immune behavioral observable for the present seam
//! is the spec-mandated `present` trace event recording the active (elected)
//! backend (ENTRIES.md:63–64, :137–139; ARCH §7.7 / `docs/ARCHITECTURE.md:2801`).
//! Greened by execution card **p7-NN-B** (the present-trace emit in `redraw()`,
//! driven by the per-window elected backend). Registry / INDEX pointer:
//! `docs/build/phase7-MetalGPU/INDEX.md` (entry E3).
//!
//! ## D6 witness kind — **kind-2, behavioral RED on pure logic / spec-mandated trace**
//!
//! Per D6 (ENTRIES.md:54–71) an on-screen Metal `present()` / swapchain-flip
//! CANNOT be witnessed headless. BUT "the `present` trace records the active
//! backend" is one of the three behaviors D6 explicitly lists as the **strongest
//! headless-testable** ones (ENTRIES.md:63–64). This is AP#15-legal as a TRACE
//! observable **only** because the SPEC MANDATES THE TRACE CONTENT ITSELF —
//! `docs/ARCHITECTURE.md:2801` reads: *"The `present` trace event records
//! `backend: \"softbuffer\"` instead of `\"metal\"`/`\"vulkan\"`."* That makes the
//! `present` event's `backend` field the genuine spec observable, NOT a
//! return-value / `NextWake` / trace-as-proxy. The binding doctrine in
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` states the carve-out verbatim: *"A
//! trace event is a valid observable ONLY when the SPEC mandates the trace
//! content itself, e.g. E3 'present records the active backend'."*
//!
//! ## The observable it asserts (band-aid-immune)
//!
//! Under a `TestSubscriber::install()` RAII guard, after a pumped/headless
//! redraw driven through the production-reachable present seam
//! (`openapp_platform::run_synthetic` — the same __test-support frame driver the
//! Phase-0 soak ship-gate uses, whose paint loop is where E3's present-trace
//! emit lands), the captured trace ring MUST contain a `present` **event** whose
//! `backend` field == `"softbuffer"` on this non-`metal` build. The assertion is
//! made through the REAL captured field value via
//! `subscriber.find("present", &[("backend", OwnedFieldValue::Str("softbuffer"))])`
//! — i.e. it reads the actual recorded field, not a proxy. The softbuffer-elected
//! window is the only backend a non-`metal` planning build can elect (D7:
//! planning witnesses do NOT enable the `metal` feature; ENTRIES.md:79–81), so
//! `"softbuffer"` is exactly the literal `docs/ARCHITECTURE.md:2801` names.
//!
//! ## Why it is RED today (RIGHT-REASON RED — the gap on f69f518bc)
//!
//! There is **no `present` trace event anywhere in the tree**. The CONFIRMED
//! three-part gap (re-derived on `f69f518bc`):
//!   1. No `Backend` enum exists in any source crate — it lives ONLY in
//!      `docs/ARCHITECTURE.md:2776-2782` as prose.
//!   2. No backend-election function exists (no `resolve_backend` /
//!      `createDefault` anywhere in src).
//!   3. No present / render-backend trace event exists. The entry's hint that
//!      `backend: "softbuffer"` literals live at `app.rs:842/1559` is MISLEADING:
//!      those are `PlatformError::WindowCreation { backend: "softbuffer" }` error
//!      tags (`crates/openapp-platform/src/app.rs:842,852,1559`), NOT a present
//!      trace recording the active rendering backend. `run_synthetic`'s frame
//!      loop (`crates/openapp-platform/src/run_synthetic.rs:207–243`) emits only
//!      `frame` / `event::dispatch` / `paint::pass` spans — there is no `present`
//!      emit there nor anywhere in `crates/openapp-platform/src` or
//!      `crates/openapp-paint/src`.
//! So `subscriber.find("present", ..)` returns an EMPTY `Vec` and the assertion
//! fails at the genuine downstream check — NOT at a compile / setup / proxy
//! error. (The harness-sanity assertions below — `report.frames == FRAMES`,
//! `paint::pass` recorded, the TestSubscriber installed — all PASS, proving the
//! RED is the missing `present`+`backend` content, not broken plumbing.)
//!
//! ## The production mechanism it greens on (greenability trace — E3 / p7-NN-B)
//!
//! E3 wires, all in `openapp-platform`:
//!   (a) `#[non_exhaustive] pub enum Backend { Softbuffer, Metal, Vulkan, Auto }`
//!       (new `crates/openapp-platform/src/backend.rs`, re-exported from
//!       `lib.rs`) — election is a platform / window-creation concern (D1 forbids
//!       wgpu/GpuSurface; the painter-type swap is E1/E2's job).
//!   (b) the pure election fn `resolve_backend` (R1 — returning `ResolvedBackend`,
//!       an injected `Option<DeviceHandle>` device-init seam) encoding ARCH
//!       §7.7's order so the fallback path is unit-testable with NO live GPU.
//!   (c) `WindowConfig::backend(Backend)` builder + a `backend: Backend` field
//!       defaulting to `Backend::Auto` (D2 default-flip).
//!   (d) in the present path (`redraw()` ~`app.rs:977-1054`, and mirrored into
//!       the `run_synthetic` paint loop so it is headless-drivable), after the
//!       active backend is resolved per-window:
//!       `openapp_trace::event!("present", "backend" => active_backend_str, ..)`.
//!       `active_backend_str` derives from the per-window backend resolved at
//!       window creation (`app.rs:809-875`). On this non-`metal` build the
//!       elected backend is `"softbuffer"`, so the `present` event will carry
//!       `backend: "softbuffer"` — flipping `find(..)` non-empty → GREEN.
//!   (e) the D2 doc amendment (ARCH §7.7 opt-in→default-on, §3.1 ship criteria,
//!       §6 risk matrix) lands in the SAME commit (anti-pattern #7).
//! Reach: election fn → per-window `backend` field → read in the present loop →
//! emitted as the `present` trace `backend` field → captured by `TestSubscriber`
//! → matched by `find(..)`. That is end-to-end greenable by the declared
//! mechanism.
//!
//! ## AP#18 revert-replay
//!
//! Once E3 lands: removing the `event!("present", "backend" => ..)` line on the
//! present path deletes the `present` event → `find(..)` returns empty → this
//! test re-REDs. Re-routing the backend string to a placeholder/empty value →
//! the `Str("softbuffer")` field-constraint no longer matches → re-RED. The
//! witness tracks the wiring, not its shadow.
//!
//! ## DO NOT delete / DO NOT #[ignore] / DO NOT weaken
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): this file is committed UN-`#[ignore]`'d and STAYS RED until the
//! phase-7 E3 (p7-NN-B) execution card lands the real present-trace wiring. Do
//! NOT add `#[ignore]`, delete it, comment it out, or weaken / invert its
//! assertions. Flip it GREEN ONLY by landing the production present-trace emit
//! the E3 card specifies — never by editing the test.
//!
//! ## How to run (__test-support + openapp-trace/testing; the metal feature is NOT enabled)
//!
//! The present-seam frame driver (`run_synthetic`) is gated behind
//! `openapp-platform`'s `__test-support` feature (lib.rs:128–130, Cargo.toml:260).
//! This witness ALSO needs `openapp_trace::TestSubscriber`, which lives behind
//! `openapp-trace/testing` — a feature `openapp-platform`'s `__test-support` does
//! NOT activate (it only pulls `openapp-trace/instrumentation`). So this witness
//! adds a TEST-ONLY `[dev-dependencies]` line
//! `openapp-trace = { workspace = true, features = ["testing"] }` (never reaches
//! production builds; the workspace `openapp-trace` already ships the `testing`
//! feature — see `Cargo.toml:472`). Run with:
//!
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-platform --features __test-support \
//!     --test seam_p7_present_trace_records_backend
//! ```
//!
//! Phase-7 planning witnesses do NOT enable the `metal` feature — they assert
//! the ABSENCE of Metal wiring (D7, ENTRIES.md:79–81). The elected backend on a
//! non-`metal` build is `"softbuffer"`, which is exactly the literal ARCH §7.7 /
//! `docs/ARCHITECTURE.md:2801` mandates the present trace records.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};
use openapp_trace::{OwnedFieldValue, TestSubscriber};

/// The spec-mandated backend literal the `present` trace must record on this
/// non-`metal` planning build. `docs/ARCHITECTURE.md:2801` names it exactly:
/// *"The `present` trace event records `backend: \"softbuffer\"` ..."*. On a
/// macOS `metal` build the elected backend would be `"metal"`, but planning
/// witnesses never enable that feature (D7), so the genuinely-elected backend
/// here is `"softbuffer"`.
const EXPECTED_BACKEND: &str = "softbuffer";

/// Minimal paintable `App`. The present-trace emit E3 adds lands on the present
/// seam (the `run_synthetic` paint loop / production `redraw()`), NOT in `draw`,
/// so this App only has to be paintable — it does a light save/clip/restore so
/// the production paint dispatch is exercised each frame.
struct PresentApp;

impl App for PresentApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        painter.restore();
    }
}

/// **INTENTIONAL RED until phase7 E3 (p7-NN-B).** Driving a pumped/headless
/// redraw through the production present seam must record a `present` trace
/// event whose `backend` field == `"softbuffer"` (the softbuffer-elected window
/// on a non-`metal` build; ARCH §7.7 / `docs/ARCHITECTURE.md:2801`), captured
/// via a real `TestSubscriber` and matched on the actual field value through
/// `subscriber.find(..)`.
///
/// ## Thread affinity (Q27 / openapp-trace SAFETY contract)
///
/// `TestSubscriber::install()` and every subsequent `dispatch` must run on the
/// SAME thread, and the `InstalledTestSubscriber` `Drop` must run on the install
/// thread too (test_subscriber.rs:343–353). `run_synthetic` runs synchronously
/// on the caller's thread, so installing the guard here and driving the loop
/// here — with the guard dropped at end-of-scope on this same thread — satisfies
/// the contract by construction (the run_synthetic module rustdoc, lines
/// 159–165, names exactly this `TestSubscriber`-install-then-`run_synthetic`
/// pattern as contract-safe). This crate does NOT funnel this path through an
/// `on_main` singleton worker: `run_synthetic` + the trace subscriber slot are
/// single-thread-by-construction here (no winit / NSApp main-thread pin is
/// touched), matching the sibling `seam_lifecycle_live_dpi_change_repaints` test
/// which also drives `run_synthetic` directly on the test thread.
#[test]
fn present_seam_records_present_trace_with_softbuffer_backend() {
    // Install the in-memory TestSubscriber on THIS thread; the RAII guard
    // restores the prior (empty) slot on drop at end-of-scope, on this thread.
    let installed = TestSubscriber::install();

    // Drive >1 frame through the production present seam. Several frames so a
    // per-frame present emit is observed deterministically (the present trace is
    // a per-frame event, like `paint::pass`).
    const FRAMES: u64 = 4;
    let report = run_synthetic(
        PresentApp,
        WindowConfig::default(),
        std::iter::empty(),
        FRAMES,
    )
    .expect("run_synthetic should drive the present seam without error");

    let subscriber = installed.subscriber();

    // ── HARNESS SANITY: prove the plumbing is live so the RED below is the
    //    missing `present`+`backend` content, NOT broken setup. ───────────────
    assert_eq!(
        report.frames, FRAMES,
        "harness sanity: run_synthetic must have run {FRAMES} frames (got {})",
        report.frames
    );
    assert_eq!(
        subscriber.count_events_named("paint::pass"),
        0,
        "harness sanity: `paint::pass` is emitted as a SPAN, not an event — \
         count_events_named must be 0 (this confirms the TestSubscriber is \
         capturing and that event-vs-span classification works; the present \
         trace E3 adds is an EVENT, asserted below via count_events_named)."
    );
    assert_eq!(
        subscriber.count_spans_named("paint::pass") as u64,
        FRAMES,
        "harness sanity: the TestSubscriber must have captured one `paint::pass` \
         span per frame ({FRAMES}); if this fails the subscriber/driver wiring \
         is broken, not the (separate) present-trace gap."
    );

    // ── DOWNSTREAM ASSERTION 1: at least one `present` EVENT was recorded.
    //    RED today: `run_synthetic` emits no `present` event (only frame /
    //    event::dispatch / paint::pass spans), so this count is 0. ────────────
    let present_events = subscriber.count_events_named("present");
    assert!(
        present_events > 0,
        "no `present` trace EVENT recorded over {FRAMES} frames \
         (count_events_named(\"present\") == 0) — E3's present-trace emit (a \
         `present` event carrying a `backend` field on the present seam) is NOT \
         wired yet. Gap: no `present` emit exists in \
         crates/openapp-platform/src/run_synthetic.rs (only frame / \
         event::dispatch / paint::pass spans) nor anywhere in \
         crates/openapp-platform/src or crates/openapp-paint/src. The \
         `backend: \"softbuffer\"` literals at app.rs:842/852/1559 are \
         PlatformError::WindowCreation tags, NOT this present trace. \
         EXPECTED RED until phase7 E3 (p7-NN-B)."
    );

    // ── DOWNSTREAM ASSERTION 2 (band-aid-immune, the spec observable): the
    //    captured `present` event carries `backend == "softbuffer"`, read from
    //    the REAL recorded field value via TestSubscriber::find. This is the
    //    exact content docs/ARCHITECTURE.md:2801 mandates. Rejects the band-aids:
    //    a `present` event without a `backend` field, an empty/placeholder
    //    backend, a non-Str backend, or a garbage identifier — none of them
    //    satisfy the Str("softbuffer") field constraint. ──────────────────────
    let matches = subscriber.find(
        "present",
        &[(
            "backend",
            OwnedFieldValue::Str(EXPECTED_BACKEND.to_string()),
        )],
    );
    assert!(
        !matches.is_empty(),
        "captured {present_events} `present` event(s), but NONE carry \
         `backend == \"{EXPECTED_BACKEND}\"`. E3 mandates the present trace \
         record the active (elected) backend (ARCH §7.7 / \
         docs/ARCHITECTURE.md:2801: 'The `present` trace event records \
         backend: \"softbuffer\" ...'). On this non-`metal` planning build the \
         softbuffer-elected window must record backend=\"{EXPECTED_BACKEND}\". \
         Captured present records (for triage): {:?}. \
         EXPECTED RED until phase7 E3 (p7-NN-B) wires the per-window elected \
         backend into the present-trace emit.",
        subscriber
            .find("present", &[])
            .iter()
            .map(|r| r.fields.clone())
            .collect::<Vec<_>>()
    );
}
