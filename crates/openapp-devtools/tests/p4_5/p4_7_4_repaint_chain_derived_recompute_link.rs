// P4.7.4 (LANDED): un-quarantined by the P4.7.4 maker. The Step-4
// painted-chain structural readback `RepaintChainPaneWidget::painted_chain_rows()
// -> Vec<PaintedChainRow>` (each row carrying its rendered `.label: String`,
// analogous to `FrameFlameGraphPane::painted_bars_detailed()`) now exists,
// so this witness compiles + runs RED→GREEN against the real pane. The
// prior `#![cfg(any())]` quarantine is removed.
//! P4.7.4 — AP#15 RED rendered-structure witness **W3 (AC-3)**: the
//! **Repaint Chain** pane must surface the `derived::recompute` MIDDLE HOP
//! of a repaint cascade as a DISTINGUISHED, LABELED causality row — the
//! PLAN §8.5 #40 (L1528) link
//! `widget::paint(text) ← derived::recompute ← signal::set ← event::dispatch(button)`
//! and ARCH §15.5 (L6081) "the full causality graph for one repaint".
//!
//! # The card this proves (P4.7.4, AC-3 — the `derived::recompute` link)
//!
//! P4.7.4 reconstructs the cascade root by **correlation** (NOT a literal
//! parent walk from `widget::paint`, which is IMPOSSIBLE on a real frame —
//! see the card's §2a/§2d re-scope + architectural_debt Entry 23):
//!   - **Edge A — dirty-attribution.** Bridge the clicked `widget::paint`
//!     to the `signal::set`(s) that dirtied it (the §12.3 dirty-attribution
//!     edge the runtime already computes; the Dirty Diff pane renders the
//!     same edge).
//!   - **Edge B — within-step parent.** Walk that `signal::set`'s REAL
//!     within-step parent chain via `current_parent()` to reach the
//!     `effect::run` / `event::dispatch` cascade root. When a memo
//!     recomputed in this cascade, that Edge-B chain PASSES THROUGH a
//!     `derived::recompute` span (`graph.rs:551` — emitted as a
//!     `span_enter!("derived::recompute", "comp_id" => …)` /
//!     `span_exit!` pair wrapping the recompute closure).
//!
//! AC-3's load-bearing claim: the pane RENDERS that middle hop as a row
//! whose label DISTINGUISHES it (e.g. a `"derived::recompute (memo
//! recompute)"` / "↳ recomputed" marker), so the user sees the causality
//! hop, not a generic span row. The hop sits on the **`signal::set`'s
//! within-step (Edge-B) chain**, NOT on `widget::paint`'s parent chain.
//!
//! # Why this is a RENDERED-STRUCTURE witness, not a mechanism one
//!
//! Per the Phase-4.4 pixel-witness BINDING (INDEX §"Test doctrine"), the
//! conformance-floor guards for this hop are SOURCE-PRESENCE — **C15**
//! (`arch_s15_c15_repaint_chain_renders_derived_recompute_link`,
//! `…-panes.rs:362`: `code.contains("derived::recompute")` across the
//! whole `src/` tree, ZERO hits at HEAD) — and they are the FLOOR, not the
//! acceptance PROOF: a `derived::recompute` token in source can be present
//! while the user-visible pane never paints a distinguished hop (a
//! green-but-broken render — the exact F10 failure mode the BINDING
//! guards against). This witness sits ABOVE C15.
//!
//! It (a) drives a **production-shape** frame
//! (`install_devtools → WidgetApp::draw → Runtime::tick` via
//! `HeadlessHarness` + Seam A `tick_with_events`, the P4.4.6b shape —
//! NEVER `open_secondary_window`, NEVER a hand-built span tree) whose root
//! owns a `derived(...)` memo so the live ring carries a REAL
//! `derived::recompute` span (`graph.rs:551`) on the dirtying
//! `signal::set`'s within-step (Edge-B) chain; then (b) paints the real
//! `RepaintChainPaneWidget` over the SAME shared ring through the
//! production runtime walk; then (c) reads the pane's PAINTED CHAIN ROWS
//! (the Step-4 structural readback) and asserts one rendered row's label
//! distinguishes the `derived::recompute` hop. The label is the
//! band-aid-immune observable: a pixel-only sample in a row band could not
//! tell a generic span-name row from a distinguished `derived::recompute`
//! row, so this witness reads the rendered LABEL, exactly the AC-3 claim.
//!
//! # Why RED when un-gated (the documented spec-gap, finding C15 / AC-3)
//!
//! At HEAD `repaint_chain.rs` renders generic rows from
//! `DirtyDiff::walk_ancestors` — a pure parent walk from `widget::paint`
//! (`panes.rs:692-761`) that on a REAL frame reaches only
//! `widget::paint → paint::pass → frame` (the cascade-root spans are
//! step-1/step-4 SIBLINGS that exited before step-8 paint opened — card
//! §2d). It NEVER reaches the `signal::set`'s within-step chain, so it
//! never sees the `derived::recompute` span at all; the token
//! `"derived::recompute"` appears NOWHERE in `src/` (C15 RED). Therefore
//! no painted row distinguishes the hop ⇒ the assertion FAILS. It goes
//! GREEN only when P4.7.4 lands the Edge-A→Edge-B correlation
//! reconstruction AND renders the `derived::recompute` hop as a labeled
//! row — it cannot pass while the pane only renders a generic parent walk.
//!
//! # Greenability — the planned wiring genuinely reaches THIS observable
//!
//! P4.7.4 Step 1 reconstructs the cascade by correlation (Edge A + Edge
//! B), Step 3 names + labels the `derived::recompute` hop when an Edge-B
//! row's `name == "derived::recompute"`, and Step 4 records the rendered
//! chain (label per row) in a `Cell`/`RefCell` exposed by the structural
//! accessor this witness reads (mirroring `painted_bars_detailed`). The
//! producer ALREADY emits the real `derived::recompute` span at
//! `graph.rs:551` when a derived recomputes during step-4 `flush_signals`
//! (no producer change needed — card §2d), and this witness's root forces
//! exactly that recompute on the driven frame. So the end-to-end chain
//! producer(`derived::recompute` span)→ring→Edge-B correlation→labeled
//! render→structural readback genuinely reaches the asserted observable.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::{ChainAncestor, DirtyDiff};
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, RepaintChainPaneWidget,
};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal, Signal};
use openapp_trace::SpanId;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ════════════════════════════════════════════════════════════════════════
//  A production-shape inspected root that drives a REAL repaint cascade
//  THROUGH a `derived(...)` memo, so the live ring carries a real
//  `derived::recompute` span (`graph.rs:551`) on the dirtying
//  `signal::set`'s within-step (Edge-B) chain.
//
//  Cascade (PLAN §8.5 #40):
//    click button → handler writes `src` (signal::set, in-tick under the
//      live frame via Seam A) → step-4 `flush_signals` recomputes the
//      `doubled` derived that reads `src` (a `derived::recompute` span
//      under `frame`) → an `effect` reading `doubled` keeps the memo
//      live + provides the `effect::run` cascade root → the root repaints
//      (widget::paint).
//
//  `derived` recomputes during `flush` ONLY when a tracked dep was
//  written AND a live subscriber keeps it dirty-tracked; the `effect`
//  reading `doubled` is that live subscriber (it subscribes to `doubled`,
//  which transitively tracks `src`), so writing `src` marks `doubled`
//  dirty and `flush_signals` re-runs the `derived::recompute`. All bodies
//  are pure reads / one-shot writes (peek+set, no reactive self-read) →
//  no feedback loop.
// ════════════════════════════════════════════════════════════════════════

struct DerivedCascadeRoot {
    /// The source signal the handler writes in-tick. Its `signal::set`
    /// event parents to the live `event::dispatch` span (on the frame
    /// chain) when driven via Seam A.
    src: Signal<u32>,
    /// A memo that READS `src` (subscribes to it). When `src` is written
    /// and `flush_signals` drains, this recomputes — emitting the real
    /// `derived::recompute` span (`graph.rs:551`) the AC-3 hop names.
    /// Held (not read) to keep the memo alive for the cascade — and under the
    /// V2 unit-ownership model this field IS the memo's lifetime: a `derived`
    /// is retired when its LAST handle drops, not by any scope sweep, so
    /// dropping this field would stop the recompute and delete the AC-3 hop.
    _doubled: ReadSignal<u32>,
    /// Keeps the memo dirty-tracked + alive: an effect that READS
    /// `doubled` (transitively `src`). Dropping the handle disposes it.
    _effect: EffectHandle,
}

impl DerivedCascadeRoot {
    fn new() -> Self {
        let src = Signal::new(0u32);
        // The memo reads `src` (tracks it). `derived` returns a READ-ONLY
        // `ReadSignal<T>` — there is no separate `Memo<T>` (see openapp-signals
        // lib.rs), and the output is deliberately not writable (finding N2).
        let read_src = src.clone();
        let doubled = derived(move || read_src.get().wrapping_mul(2));
        // The effect reads `doubled` (subscribes), so a write to `src`
        // marks `doubled` dirty → `flush_signals` recomputes it
        // (`derived::recompute`). The body is a pure read → no cascade.
        let read_doubled = doubled.clone();
        let eff = guarded_effect(move || {
            let _ = read_doubled.get();
        });
        Self {
            src,
            _doubled: doubled,
            _effect: eff,
        }
    }
}

impl Renderable for DerivedCascadeRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Opaque fill so the paint pass has real work (a `widget::paint`
        // span under `frame` — the clicked-paint the chain reconstructs
        // back to its cascade root).
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for DerivedCascadeRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            // In-tick write under the live frame (Seam A step-1 drain).
            // Emits `signal::set` (parent = `event::dispatch` span) AND
            // marks `doubled` dirty → step-4 `flush_signals` recomputes it
            // → a real `derived::recompute` span fires under `frame`.
            let next = self.src.peek().wrapping_add(1);
            self.src.set(next);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "DerivedCascadeRoot"
    }
}

/// Borrow the root `RepaintChainPaneWidget` from a pane-root harness's
/// live arena (mirrors p4_4_6b's `with_pane` downcast). The pane-render
/// harness's App root IS the pane, so the runtime root downcasts to it.
fn with_repaint_chain_pane<R>(
    harness: &HeadlessHarness<WidgetApp>,
    f: impl FnOnce(&RepaintChainPaneWidget) -> R,
) -> R {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<RepaintChainPaneWidget>()
        .expect("the pane-render harness root IS a RepaintChainPaneWidget");
    f(pane)
}

// ════════════════════════════════════════════════════════════════════════
//  Witness W3 — the painted chain distinguishes the `derived::recompute`
//  middle hop (AC-3).
//
//  RED when un-gated: the HEAD pane renders generic parent-walk rows and
//  never reaches / labels the `derived::recompute` hop; the token appears
//  nowhere in `src/` (C15 RED). GREEN when P4.7.4 lands the Edge-A→Edge-B
//  correlation reconstruction + the labeled `derived::recompute` render +
//  the Step-4 structural readback.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn repaint_chain_pane_renders_derived_recompute_link_from_edge_b() {
    on_main(|| {
        // ─── (1) PRODUCER: drive a production-shape frame whose cascade
        //     passes through a real `derived::recompute` span. Warmup tick
        //     (registers the effect's first run + lays out), then a Seam-A
        //     in-tick MouseDown so the handler's `signal::set` fires inside
        //     the live frame and `flush_signals` recomputes `doubled`.
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer_app = WidgetApp::new(|| WidgetApp::root(DerivedCascadeRoot::new()));
        let mut producer: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = producer_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = producer.tick(); // warmup: layout + effect first-run
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));
        let _ = producer.tick(); // settle a completed frame

        // Non-vacuity: the drive must land a real `derived::recompute`
        // span in the shared ring (the producer side of AC-3). This is a
        // PRODUCER sanity guard, NOT the acceptance assertion — the
        // acceptance is the RENDERED labeled row below. If this fails, the
        // cascade did not recompute the memo (harness/drive broken),
        // masking the real RED reason.
        let derived_recompute_in_ring =
            with_current_subscriber(|sub| sub.records().any(|r| r.name == "derived::recompute"))
                .unwrap_or(false);
        assert!(
            derived_recompute_in_ring,
            "[P4.7.4 W3 non-vacuity] the production cascade (click → signal::set → \
             flush_signals memo recompute) must land a real `derived::recompute` span \
             (graph.rs:551) in the shared ring — the producer half of the AC-3 hop. \
             None present: the `doubled` memo did not recompute in-tick (drive broken)."
        );

        // Also confirm the clicked paint span + a dirtying signal write
        // exist (the Edge-A source the correlation bridges from).
        let (target, chain): (Option<SpanId>, Vec<ChainAncestor>) =
            with_current_subscriber(|sub| {
                let t = DirtyDiff.most_recent_paint_span(sub);
                let c = t
                    .map(|t| DirtyDiff.walk_ancestors(sub, t))
                    .unwrap_or_default();
                (t, c)
            })
            .unwrap_or((None, Vec::new()));
        assert!(
            target.is_some(),
            "[P4.7.4 W3 non-vacuity] the production drive must land a widget::paint span \
             (the pane's auto-show target). Got none — the harness/drive is broken. \
             chain={chain:?}"
        );

        // ─── (2) RENDER: paint the real RepaintChainPaneWidget over the
        //     SAME shared ring through the production runtime walk
        //     (App::draw → Runtime::layout → Runtime::paint → paint_subtree).
        //     Two ticks: layout-then-paint commit.
        let pane_app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
            WidgetApp::root(RepaintChainPaneWidget::new())
        }));
        let mut pane_harness: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = pane_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();

        // ─── (3) ACCEPTANCE: read the PAINTED chain rows (the P4.7.4
        //     Step-4 structural readback) and assert one rendered row's
        //     label DISTINGUISHES the `derived::recompute` causality hop
        //     (AC-3). The label — not a bare pixel band — is the
        //     band-aid-immune observable: it proves the pane reconstructed
        //     the Edge-B chain AND labeled the memo recompute, exactly the
        //     §15.5 / PLAN #40 middle link.
        let painted_rows = with_repaint_chain_pane(&pane_harness, |pane| {
            // P4.7.4 Step-4 accessor: the painted chain rows with their
            // rendered labels. The maker names + exposes this when the
            // correlation reconstruction lands; un-gating this file picks
            // up the real accessor name.
            pane.painted_chain_rows()
        });

        assert!(
            !painted_rows.is_empty(),
            "[P4.7.4 W3 non-vacuity] the RepaintChainPaneWidget must paint a non-empty \
             reconstructed chain over the driven ring (the cascade-root reconstruction). \
             Got zero painted rows — the pane rendered the empty hint, masking the RED \
             reason."
        );

        let derived_hop = painted_rows
            .iter()
            .find(|row| row.label.contains("derived::recompute"));
        assert!(
            derived_hop.is_some(),
            "[ARCH §15.5 L6081 / PLAN §8.5 #40 L1528 — the `derived::recompute` middle \
             hop] the RepaintChain pane must render the memo-recompute hop of the cascade \
             as a DISTINGUISHED, LABELED row (the §15.5 'full causality graph for one \
             repaint': widget::paint ← derived::recompute ← signal::set ← event::dispatch). \
             Drove a production frame whose cascade passes through a REAL `derived::recompute` \
             span (graph.rs:551, confirmed present in the ring above) on the dirtying \
             signal::set's within-step (Edge-B) chain, then painted the real \
             RepaintChainPaneWidget over that ring and read its painted chain rows. NO \
             rendered row's label distinguishes the `derived::recompute` hop. At HEAD the \
             pane renders only a generic parent walk from widget::paint (panes.rs:692-761) \
             that reaches paint::pass→frame and never the signal::set's within-step chain, \
             so the `derived::recompute` span is never reached or labeled (C15: the token \
             appears nowhere in src/). Implement the Edge-A (dirty-attribution) → Edge-B \
             (within-step parent) correlation reconstruction and render the \
             `derived::recompute` hop as a labeled row to green this. \
             Painted rows: {:?}",
            painted_rows
                .iter()
                .map(|r| r.label.as_str())
                .collect::<Vec<_>>()
        );

        // Stronger structural claim (AC-3 topology): the labeled hop sits
        // on the Edge-B chain — i.e. BETWEEN the dirtying `signal::set` and
        // the `effect::run`/`event::dispatch` cascade root — NOT on
        // widget::paint's parent chain. We assert ordering over the painted
        // rows: a `signal::set`-bearing row precedes the `derived::recompute`
        // row, which precedes the cascade-root (`effect::run`/`event::dispatch`)
        // row.
        let idx = |needle: &str| painted_rows.iter().position(|r| r.label.contains(needle));
        let i_signal = idx("signal::set");
        let i_derived = idx("derived::recompute");
        let i_root = idx("effect::run").or_else(|| idx("event::dispatch"));
        if let (Some(s), Some(d), Some(r)) = (i_signal, i_derived, i_root) {
            assert!(
                s < d && d < r,
                "[AC-3 Edge-B topology] the `derived::recompute` hop must render BETWEEN the \
                 dirtying signal::set row and the cascade-root (effect::run/event::dispatch) \
                 row — the PLAN #40 ordering widget::paint ← derived::recompute ← signal::set \
                 ← event::dispatch reconstructed via Edge A then Edge B. Got row indices: \
                 signal::set={s}, derived::recompute={d}, cascade-root={r}. Painted rows: {:?}",
                painted_rows
                    .iter()
                    .map(|r| r.label.as_str())
                    .collect::<Vec<_>>()
            );
        }
    });
}
