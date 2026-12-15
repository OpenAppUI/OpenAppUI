//! Phase 6.4 (p64-03) — BEHAVIORAL acceptance witness for the `DockArea`
//! float + drag-rearrange interaction (the v0.1 "pro app shell"
//! tearable/dockable panel surface — WIDGETS.md §A.1.1, docs/WIDGETS.md:2425).
//!
//! GREEN now that p64-03 landed the drag/float wiring (the panel
//! `DragSource<DockPanelId>` + region/float `DropTarget<DockPanelId>` whose
//! `on_drop` edits the `Signal<DockLayout>`, the host re-reads it on re-solve,
//! and the `panel_node_id_for_test_support` accessor). RED before that wiring
//! (the original greenfield form NAMED an absent API ⇒ compile-RED; at exec the
//! behavioral arms were UPGRADED to the LANDED p64-01 tree API — same band-aid-
//! immune observables, no assertion weakened). The dual public-surface guards
//! pin p64-01's re-export and green with it.
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! The HEADLINE observable is a **drag-driven LAYOUT MUTATION**, not a trace:
//! a real `DragEvent` sequence routed through the PRODUCTION
//! `Runtime::dispatch_drag_event::<DockPanelId>` path must edit the
//! `Signal<DockLayout>` that `DockArea`'s connected layout re-reads, so that
//! after re-solving, the dragged panel's **resolved arena rect MOVED**:
//!
//!   * `p64_dock_drag_into_region_moves_resolved_rect` — drop a panel onto a
//!     *different* dock region; the panel's `bounds_for_test_support()` rect
//!     must change (it now resides in the drop region, not its original
//!     region). A no-op `on_drop` leaves the rect identical ⇒ RED.
//!   * `p64_dock_tear_to_float_moves_panel_into_overlay` — drop a panel onto
//!     the float/tear zone; the panel leaves the in-dock region and its
//!     resolved rect becomes the FLOAT rect (read from
//!     `bounds_for_test_support()`), residing in the floating-overlay layer
//!     rather than the docked grid.
//!
//! This is a REAL signal-write → re-solve. The arena rect (the genuine
//! downstream observable) is read from `Runtime::bounds_for_test_support()`
//! — the exact production-path harness `tests/common/mod.rs`
//! `lay_out_flex_via_production` uses, and the exact drag-driven mutation
//! shape `tests/damage_idle_skip_tree_reorder_paints.rs` uses
//! (`set_root` → `layout` → `dispatch_drag_event::<T>(Start/Over/Drop)` →
//! re-`layout` → read bounds). It is NOT a `drag::drop` trace assertion and
//! NOT a `dispatch_drag_event` return-value proxy.
//!
//! # Greens on (p64-03 — the float+drag card)
//!
//!   * each `DockPanel` is a `DragSource<DockPanelId>` (the panel is the drag
//!     handle; its payload is its own `DockPanelId`) registered into the arena's
//!     drag-source registry;
//!   * each `DockPanel`'s region (and its own interior float/tear zone) is a
//!     `DropTarget<DockPanelId>`, registered into the arena (the `Tree<N>`
//!     two-registrar precedent — `crates/openapp-widgets/src/tree/widget.rs:1140`);
//!     its `on_drop` body EDITs the `Signal<DockLayout>` (`move_panel` to dock
//!     into the region, `float_panel` to tear out) — a `&self` signal write, the
//!     framework's load-bearing widget discipline (`DropTarget::on_drop`
//!     rustdoc, `crates/openapp-widget/src/drag.rs:170`);
//!   * `DockArea`'s connected layout reads that `Signal<DockLayout>` in its own
//!     `structural_placement` body (the RadioGroup/DisclosureGroup self-managing
//!     state idiom — NOT a `dynamic()`/`show` reactive-swap node, which is DEAD
//!     on the real prod mount path — so the re-solve sees the new placement);
//!   * `DockArea` / `DockPanel` / `DockPanelId` / `DockLayout` re-export from
//!     BOTH `crates/openapp-widgets/src/lib.rs` (crate-root `pub use`) AND the
//!     umbrella `pub mod prelude` block (`crates/openapp/src/lib.rs`, ~:1390) —
//!     p64-01's re-export, pinned by the public-surface guards below.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `on_drop` body's `Signal<DockLayout>` edit (make `on_drop`
//! a no-op) re-REDs the moved-rect assertions: the panel's resolved arena
//! rect is unchanged across the drop, so
//! `moved_rect != original_rect` fails. Reverting the float-zone `on_drop`
//! re-REDs the tear assertion (the panel never enters the overlay layer).
//!
//! # Public-surface guards (source-presence — pin BOTH re-export sites)
//!
//! Per the planning doctrine "a new-widget public-surface witness MUST pin
//! BOTH the top-level openapp_widgets re-export AND the umbrella prelude
//! block (extract the prelude body so a top-level-only add can't
//! false-green)", the `#[test]` source-presence guards below assert the four
//! dock symbols are re-exported at the `openapp-widgets` crate root AND
//! inside the EXTRACTED `pub mod prelude { … }` body of
//! `crates/openapp/src/lib.rs`. The prelude body is sliced out of the file
//! so a crate-root-only addition (re-exporting at the top level but
//! forgetting the prelude line) cannot satisfy the prelude guard. These run
//! once the behavioral half compiles (i.e., once the dock card lands the
//! types), and they re-RED if either re-export site is dropped.
//!
//! DO NOT delete, #[ignore], or weaken/invert this test. AP#15 acceptance
//! witness — GREEN now that p64-03's drag/float wiring landed; it re-REDs the
//! instant the `on_drop` `Signal<DockLayout>` edit is reverted (AP#18 above).
//! Registry: `docs/build/phase6.4-ProAppStructural/INDEX.md`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::fs;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;

// The dock surface this card wires. The behavioral arms drive the LANDED API
// (p64-01's `DockLayout` tree + `dock_area().layout(sig).panel(..)` builder +
// this card's `panel_node_id_for_test_support` accessor); the public-surface
// guards below pin the dual re-export of these four symbols.
use openapp_widgets::{dock_area, dock_panel, DockArea, DockLayout, DockNode, DockPanelId};

use common::{on_main, test_box};

/// Two stable panel ids — the `DockLayout::Leaf` keys.
const PANEL_L: DockPanelId = DockPanelId::named("1");
const PANEL_R: DockPanelId = DockPanelId::named("2");

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Read a `DockPanel`'s resolved arena rect from the production
/// `bounds_for_test_support` sidecar (the band-aid-immune observable). The
/// dragged panel's id is resolved via the `DockArea`'s __test-support panel
/// id→`WidgetId` map (`panel_node_id_for_test_support`), which the card adds
/// alongside the existing `bounds_for_test_support` accessor.
fn panel_rect(
    runtime: &Runtime,
    dock_id: WidgetId,
    panel: DockPanelId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)
        .expect("DockArea must record a WidgetId for each placed DockPanel");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed DockPanel must have a resolved arena rect")
}

// NB: `DockPanelId` is the named leaf key; the witness uses the
// `PANEL_L`/`PANEL_R`
// constants as those keys.

// ── HEADLINE behavioral witness: dock-into-region ──────────────────────────
//
// A drag of a panel header (DragSource<DockPanelId>), dropped onto a
// DIFFERENT dock region (DropTarget<DockPanelId>), edits the
// Signal<DockLayout>; after re-layout the dragged panel's resolved arena
// rect MOVED. Band-aid-immune: a no-op on_drop leaves the rect identical.
#[test]
fn p64_dock_drag_into_region_moves_resolved_rect() {
    on_main(|| {
        // Two panels in a horizontal split (LEFT | RIGHT) of a DockArea backed
        // by a Signal<DockLayout> (p64-01's landed tree model).
        let left = PANEL_L;
        let right = PANEL_R;
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(left), 1.0),
            DockNode::new(DockLayout::leaf(right), 1.0),
        ]);
        let window = WindowId::from_raw(NonZeroU64::new(0x6401_D0C4).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(left, test_box(50.0, 50.0)))
                .panel(dock_panel(right, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // The LEFT panel's resolved rect before the drag (its in-dock-left
        // placement).
        let before = panel_rect(&runtime, dock_id, left);

        // Cursor over the RIGHT region — the drop target the LEFT panel is
        // being dragged into. (Right half of the viewport.)
        let right_region_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.75, VIEWPORT.height * 0.5);
        let header_source = runtime
            .root()
            .expect("the mounted root is the live drag source");

        // The production drag lifecycle: Start (snapshot the LEFT panel id),
        // Over (hit-test the RIGHT region), Drop (fire the region's on_drop,
        // which edits Signal<DockLayout> to move `left` into the RIGHT region).
        runtime.dispatch_drag_event::<DockPanelId>(DragEvent::Start {
            source_id: header_source,
            payload: left,
            cursor: right_region_cursor,
        });
        runtime.dispatch_drag_event::<DockPanelId>(DragEvent::Over {
            cursor: right_region_cursor,
        });
        runtime.dispatch_drag_event::<DockPanelId>(DragEvent::Drop {
            cursor: right_region_cursor,
        });

        // Apply the on_drop's pending Signal write, then re-solve so the
        // DockArea layout body re-reads the mutated DockLayout.
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = panel_rect(&runtime, dock_id, left);

        // THE WITNESS (band-aid-immune): the dragged panel's resolved arena
        // rect MOVED — it now sits in the RIGHT region, not the LEFT. A
        // no-op on_drop (the AP#18 revert) leaves `after == before` ⇒ RED.
        let moved = (after.origin.x - before.origin.x).abs() > 1.0
            || (after.origin.y - before.origin.y).abs() > 1.0
            || (after.size.width - before.size.width).abs() > 1.0
            || (after.size.height - before.size.height).abs() > 1.0;
        assert!(
            moved,
            "P64 WITNESS (INTENDED RED until the dock-area card wires the \
             region DropTarget<DockPanelId>::on_drop to edit Signal<DockLayout> \
             + DockArea re-reads it on re-solve): dropping the LEFT panel onto \
             the RIGHT region must MOVE its resolved arena rect, but it was \
             unchanged ({before:?} → {after:?}). The drop did not mutate the \
             layout, or the layout body did not re-read the Signal."
        );

        // Direction sanity: the moved panel now lives in the right half (its
        // origin.x crossed the viewport midline) — proving it landed in the
        // RIGHT region, not merely jittered.
        assert!(
            after.origin.x >= VIEWPORT.width * 0.5 - 1.0,
            "the moved LEFT panel must reside in the RIGHT dock region (origin.x \
             past the viewport midline {}), got origin.x={}",
            VIEWPORT.width * 0.5,
            after.origin.x
        );
    });
}

// ── HEADLINE behavioral witness: tear-to-float ─────────────────────────────
//
// Dropping a panel onto the float/tear zone removes it from its in-dock
// region and re-homes it in the floating-overlay layer; its resolved rect
// becomes the FLOAT rect (the DockLayout's recorded float placement).
#[test]
fn p64_dock_tear_to_float_moves_panel_into_overlay() {
    on_main(|| {
        // A single panel — its docked region IS the full box, and its interior
        // IS the tear/float zone (v0.1: the panel-onto-itself gesture is the
        // tear).
        let left = PANEL_L;
        let tree = DockLayout::leaf(left);
        let window = WindowId::from_raw(NonZeroU64::new(0x6401_F10A).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(left, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // Premise: the panel starts DOCKED (its rect is the docked placement,
        // not a free-floating overlay rect).
        let docked_rect = panel_rect(&runtime, dock_id, left);

        // Drop on the tear/float zone — a point over the panel's own interior
        // (center of the canvas; the panel-onto-itself gesture is the tear).
        let tear_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.5, VIEWPORT.height * 0.4);
        let header_source = runtime
            .root()
            .expect("the mounted root is the live drag source");
        runtime.dispatch_drag_event::<DockPanelId>(DragEvent::Start {
            source_id: header_source,
            payload: left,
            cursor: tear_cursor,
        });
        runtime.dispatch_drag_event::<DockPanelId>(DragEvent::Drop {
            cursor: tear_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // THE WITNESS (band-aid-immune): the panel left the in-dock region
        // and now resides in the floating-overlay layer — its resolved arena
        // rect is the FLOAT rect, materially changed from the docked
        // left-strip placement. A no-op tear `on_drop` leaves it docked ⇒ the
        // rect is unchanged ⇒ RED. (Per the task's tear observable: "the
        // panel left the in-dock region and now resides in the
        // floating-overlay layer (its rect is the float rect, read from
        // bounds_for_test_support)".)
        let floated_rect = panel_rect(&runtime, dock_id, left);
        let rehomed = (floated_rect.origin.x - docked_rect.origin.x).abs() > 1.0
            || (floated_rect.origin.y - docked_rect.origin.y).abs() > 1.0
            || (floated_rect.size.width - docked_rect.size.width).abs() > 1.0
            || (floated_rect.size.height - docked_rect.size.height).abs() > 1.0;
        assert!(
            rehomed,
            "P64 WITNESS (INTENDED RED until the dock-area card wires the float \
             DropTarget<DockPanelId>::on_drop to re-home the panel into the \
             overlay layer of Signal<DockLayout> + DockArea solves the float \
             placement): the torn-out panel's resolved arena rect must become \
             the FLOAT rect (it left the docked left-strip for the overlay \
             layer), but it was unchanged ({docked_rect:?} → {floated_rect:?})."
        );
    });
}

// ── Public-surface guards (source-presence; pin BOTH re-export sites) ───────
//
// These run once the behavioral half above compiles (i.e., once the dock
// card lands the four symbols). They use only `std::fs`, comment-stripped,
// so a doc-comment occurrence cannot false-green them, and they slice the
// umbrella `pub mod prelude { … }` body OUT of `openapp/src/lib.rs` so a
// crate-root-only re-export cannot satisfy the prelude guard.

/// Read a workspace-relative source file, returning `""` if absent.
fn read_workspace_src(rel: &str) -> String {
    // CARGO_MANIFEST_DIR = .../crates/openapp-widgets; climb to the
    // workspace root (../..) then descend into the requested crate path.
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push_str("/../../");
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc/comment occurrence can not
/// false-green a source-presence guard (AP#15 idiom — mirrors
/// `tests/spec_red_p61_icon_widget_surface.rs`).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt
/// wrapping a long `pub use { … }` list across lines).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Slice the body of the umbrella `pub mod prelude { … }` block out of
/// `crates/openapp/src/lib.rs` (comment-stripped, normalized). The EXTRACTED
/// body is what the prelude guard searches — a crate-root re-export OUTSIDE
/// this block cannot false-green it.
fn umbrella_prelude_body() -> String {
    let lib = normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp/src/lib.rs",
    )));
    let Some(open) = lib.find("pub mod prelude {") else {
        return String::new();
    };
    let after = &lib[open + "pub mod prelude {".len()..];
    // Walk brace depth to find the matching close of the prelude module.
    let mut depth = 1usize;
    let mut end = after.len();
    for (idx, ch) in after.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    after[..end].to_string()
}

// SOURCE-PRESENCE (a): the four dock symbols are re-exported at the
// `openapp-widgets` CRATE ROOT.
#[test]
fn dock_symbols_reexported_at_widgets_crate_root() {
    let src = normalize_ws(&strip_comments(&read_workspace_src(
        "crates/openapp-widgets/src/lib.rs",
    )));
    for sym in ["DockArea", "DockPanel", "DockPanelId", "DockLayout"] {
        assert!(
            src.contains(sym),
            "phase6.4 dock-area requires `{sym}` re-exported at the \
             `openapp-widgets` crate root (e.g. `pub use dock::{{DockArea, \
             DockPanel, DockPanelId, DockLayout}};`, mirroring `pub use \
             tree::…`). Absent today (checked comment-stripped)."
        );
    }
}

// SOURCE-PRESENCE (b): the four dock symbols ALSO appear inside the EXTRACTED
// umbrella `pub mod prelude` body — a crate-root-only add can't false-green
// this (the body is sliced out of the file).
#[test]
fn dock_symbols_reexported_in_umbrella_prelude_body() {
    let body = umbrella_prelude_body();
    assert!(
        !body.is_empty(),
        "could not locate the `pub mod prelude {{ … }}` block in \
         crates/openapp/src/lib.rs — the extraction guard found no body"
    );
    for sym in ["DockArea", "DockPanel", "DockPanelId", "DockLayout"] {
        assert!(
            body.contains(sym),
            "phase6.4 dock-area requires `{sym}` re-exported INSIDE the umbrella \
             `pub mod prelude` block (crates/openapp/src/lib.rs, ~:1390) so app \
             code reaches it via `use openapp::prelude::*;` alone (Doctrine rule \
             9 — reachability is BOTH crates). Not found in the EXTRACTED prelude \
             body (a crate-root-only re-export does not satisfy this)."
        );
    }
}
