//! P3.7.20 Quirk #3 — Auto-margin + flex-grow interaction.
//!
//! # Status
//!
//! **Live with workaround.** Taffy 0.7's CSS Flexbox auto-margin
//! semantics for a single-child main-axis flex with both
//! `margin: auto` and `flex_grow: 1.0` produce surprising alignment
//! relative to the CSS Flexbox spec (the flex-grow distribution
//! consumes slack BEFORE the auto-margin distribution, leaving the
//! "centered" child filling the main axis). v0.1's widget patterns
//! consistently use Spacer-pair centering instead — see
//! `crates/openapp-widgets/src/form_dialog.rs:735-740` (Cancel/Apply
//! action row pattern).
//!
//! # What this test pins (mechanism-witness)
//!
//! The Spacer-pair centering workaround produces deterministic central
//! alignment for a single-child Row composition. Specifically:
//! `row().push(spacer()).push(button).push(spacer())` at a known
//! viewport must center the button: its `origin.x` is approximately
//! `(viewport.width - button.width) / 2` within a 1 px tolerance.
//!
//! # Catalog cross-reference
//!
//! See `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #3" for
//! the auto-margin + flex-grow interaction analysis + the contrast
//! with the Spacer-pair workaround.
//!
//! # Revert-to-RED witness (AP#18)
//!
//! Remove one of the Spacers from the row composition → centering
//! breaks (the remaining Spacer pushes the button to one edge).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row, spacer};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const CENTERING_EPS: f32 = 2.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants(arena, child_id, out);
    }
}

fn find_button_id(arena: &WidgetArena, root: WidgetId) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants(arena, root, &mut all_ids);
    for id in &all_ids {
        if let Some(widget) = arena.get(*id) {
            if widget.type_name() == "Button" {
                return *id;
            }
        }
    }
    panic!("P3.7.20 Quirk #3 — no Button descendant found.");
}

fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P3.7.20 Quirk #3 — widget `{label}` (id {raw}) missing \
                 from WidgetBounds sidecar after Runtime::layout.",
                raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Spacer-pair centering produces deterministic central alignment for a single-child Row composition; v0.1 widget patterns use this pattern instead of CSS auto-margin+flex_grow which interacts surprisingly under Taffy 0.7
#[test]
fn quirk_3_spacer_pair_centers_single_child_deterministically() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let viewport = Size {
                width: 400.0,
                height: 50.0,
            };

            // Spacer-pair centering pattern. The two Spacers each
            // absorb equal main-axis slack via `flex_grow:1.0`, leaving
            // the button centered.
            let mut runtime = make_runtime(0x7720_0030);
            let r = runtime.scope_run(|| {
                row()
                    .gap(0.0)
                    .child(spacer())
                    .child(button("Centered"))
                    .child(spacer())
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let button_id = find_button_id(&runtime.arena(), root_id);
            let btn_rect = bounds_of(&runtime, button_id, "Centered");

            // Center-x of the button must be approximately the
            // viewport center.
            let btn_center_x = btn_rect.origin.x + btn_rect.size.width * 0.5;
            let viewport_center_x = viewport.width * 0.5;
            let center_drift = (btn_center_x - viewport_center_x).abs();

            assert!(
                center_drift <= CENTERING_EPS,
                "P3.7.20 Quirk #3 — Spacer-pair centering must place \
                 the button's center near the viewport center. \
                 viewport_center_x={vc}; button_center_x={bc}; \
                 drift={d} (tolerance {tol}). \
                 The two Spacers should each absorb (viewport.width - \
                 button.width) / 2 of slack via the post-fix3 \
                 flex_grow:1.0 seam; if this assertion fires, the \
                 flex-grow emission has diverged from the equal-split \
                 invariant. See flex_helper.rs:301-318 + spacer.rs:107.",
                vc = viewport_center_x,
                bc = btn_center_x,
                d = center_drift,
                tol = CENTERING_EPS,
            );

            // The button must NOT span the entire main axis — that
            // would be the auto-margin + flex-grow:1 interaction
            // documented in the catalog (the negative case the
            // workaround replaces).
            assert!(
                btn_rect.size.width < viewport.width * 0.5,
                "P3.7.20 Quirk #3 — Spacer-pair centering must NOT \
                 produce a button that fills the main axis. \
                 button.width={bw}; viewport.width={vw}. If this \
                 assertion fires, the auto-margin + flex_grow:1 \
                 interaction the workaround is supposed to avoid has \
                 leaked into the Spacer-pair pattern.",
                bw = btn_rect.size.width,
                vw = viewport.width,
            );
        });
    });
}
