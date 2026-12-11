//! GREEN SEAM (is_red = false) — Phase 4.15 card P4.15.2 in-card extension
//! of the measure-context boundary gate. Registry:
//! docs/build/phase4.15/INDEX.md (§B GREEN seams).
//!
//! WHAT THIS PINS (the §(g) "attach a context to one PER-WINDOW-tree node
//! and assert `compute_layout_with_measure` invokes it" gate named in the
//! INDEX): the P4.15.2 retype made the per-window taffy tree's node
//! context type [`openapp_widget::WindowNodeCtx`]. This test
//! proves the retype is REAL — that the tree can now CARRY a measure
//! context on a node and that taffy's `compute_layout_with_measure`
//! reaches it — by the GENUINE downstream effect, not a "the type
//! compiles" proxy:
//!
//!   1. Build a `taffy::TaffyTree<WindowNodeCtx>` (the RETYPED type — the
//!      exact generic argument P4.15.2 installed at runtime.rs /
//!      layout.rs / layout_ctx.rs).
//!   2. Attach `WindowNodeCtx { measure: Some(cb) }` to ONE Auto-sized
//!      leaf via `new_leaf_with_context`, where `cb` pushes the resolved
//!      width to an `Rc<RefCell<Vec<_>>>` (the Cell-style observable) and
//!      returns an oracle `Size` for that width.
//!   3. Run `compute_layout_with_measure(root, available, closure)` where
//!      the closure reads the node's `Option<&mut WindowNodeCtx>`, invokes
//!      the stored `measure`, and reports the resulting `Size` back to
//!      taffy.
//!   4. ASSERT the counter incremented (the context closure was REACHED
//!      THROUGH the retyped tree) AND the node's resolved size equals the
//!      callback's returned `Size` (the genuine effect frozen into the
//!      solve).
//!
//! WHY THIS IS GREEN, NOT RED (phase-4.8 allowance, said explicitly):
//! P4.15.2 is migration INFRASTRUCTURE — it only retypes the tree's
//! generic argument; a behavioral RED would have to assert connected-tree
//! behavior no card has built yet. The machinery this test exercises
//! (`new_leaf_with_context` / `compute_layout_with_measure` over a typed
//! tree) ALREADY exists in taffy 0.7.7; the retype merely makes the
//! per-window tree ABLE to carry it. No wave-2 wiring is needed for this
//! attach-and-observe test to pass.
//!
//! MUTATION RESISTANCE — this is the mechanism DISCRIMINATOR for the
//! card's gate #5 (the retype is REAL, not a `()` alias):
//!   - If the retype were faked as `type WindowNodeCtx = ()` to dodge the
//!     work, step 2 would NOT COMPILE — you cannot store a
//!     `Some(Box<dyn Fn ...>)` measure in `()`. (And `()` has no
//!     `measure` field for the closure to read.)
//!   - If `compute_layout_with_measure` were bypassed (e.g. a measure-LESS
//!     `compute_layout`), the closure never runs and the counter stays 0
//!     (LEG 1 FAIL).
//!   - If the resolved size did not flow back from the measure result,
//!     the node's `layout().size` would not match the oracle (LEG 2 FAIL).
//!
//! AP#18: authored GREEN by P4.15.2. It asserts the retyped tree's
//! CAPABILITY to carry + invoke a node context — not bridge mechanism — so
//! it MUST stay GREEN through the wave-2/3 connected-tree cards and the
//! P4.15.13 driver swap. DO NOT delete. DO NOT `#[ignore]`. A migration
//! step that reds this file broke the node-context capability the §6.2
//! seam depends on, not this test.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_widget::WindowNodeCtx;

/// Single-line content width of the fake "text". Chosen so the chosen
/// available width (120) does not divide it exactly — the resulting line
/// count is float-robust.
const CONTENT_WIDTH: f32 = 250.0;
/// Per-line height of the fake "text".
const LINE_H: f32 = 10.0;
/// Comparison slack — far below LINE_H so a one-line error cannot hide.
const EPS: f32 = 0.01;

/// Deterministic height-for-width step function: narrower width => more
/// lines => taller. `None` = max-content single line.
fn oracle(width: Option<f32>) -> Size {
    match width {
        None => Size {
            width: CONTENT_WIDTH,
            height: LINE_H,
        },
        Some(w) if w >= CONTENT_WIDTH => Size {
            width: CONTENT_WIDTH,
            height: LINE_H,
        },
        Some(w) => {
            let w = w.max(1.0);
            let lines = (CONTENT_WIDTH / w).ceil();
            Size {
                width: w.min(CONTENT_WIDTH),
                height: lines * LINE_H,
            }
        }
    }
}

/// Attach a `WindowNodeCtx { measure: Some(cb) }` to ONE node of a
/// `TaffyTree<WindowNodeCtx>` (the P4.15.2-retyped type) and assert
/// `compute_layout_with_measure` reaches the stored closure and freezes
/// its `Size` into the solve.
#[test]
fn window_node_context_closure_invoked_through_compute_layout_with_measure() {
    // The Cell-style observable: every width the context closure was
    // invoked at, in call order.
    let calls: Rc<RefCell<Vec<Option<f32>>>> = Rc::new(RefCell::new(Vec::new()));

    // (1) The RETYPED tree — exactly the generic argument P4.15.2 installed
    // on the per-window tree (runtime.rs `Runtime::taffy`).
    let mut taffy: taffy::TaffyTree<WindowNodeCtx> = taffy::TaffyTree::new();

    // (2) Attach a measure context to ONE Auto-sized leaf. Auto sizing
    // makes taffy ASK the measure function for the node's size (vs forcing
    // a fixed `Length`), so the stored closure is what determines the
    // resolved size — the genuine effect, not a style echo.
    let calls_for_ctx = Rc::clone(&calls);
    let ctx = WindowNodeCtx {
        content_aspect: None,
        measure: Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    calls_for_ctx.borrow_mut().push(width);
                    oracle(width)
                }
            };
            openapp_widget::Measured::new(size)
        })),
    };
    let leaf_style = taffy::Style {
        size: taffy::Size {
            width: taffy::Dimension::auto(),
            height: taffy::Dimension::auto(),
        },
        ..Default::default()
    };
    let leaf = taffy
        .new_leaf_with_context(leaf_style, ctx)
        .expect("attach WindowNodeCtx to the retyped tree's leaf");

    // A definite available width of 120 forces the reflow: oracle(120) =
    // ceil(250/120) = 3 lines => height 30, width 120.
    let avail = taffy::Size {
        width: taffy::AvailableSpace::Definite(120.0),
        height: taffy::AvailableSpace::MaxContent,
    };

    // (3) THE SEAM: compute_layout_with_measure reads the node's
    // `Option<&mut WindowNodeCtx>` back out of the typed tree and invokes
    // the stored `measure` callback at the width taffy resolved.
    //
    // taffy >= 0.11: the callback IS the leaf algorithm, so the measure runs
    // inside `compute_leaf_layout` (as the shadow bridge's `solve_measured`
    // does) — the measure itself is unchanged.
    taffy
        .compute_layout_with_measure(
            leaf,
            avail,
            |inputs: taffy::LayoutInput,
             _node: taffy::NodeId,
             node_ctx: Option<&mut WindowNodeCtx>,
             style: &taffy::Style|
             -> taffy::LayoutOutput {
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, available| {
                        // Read the measure back out of the per-node context — this
                        // is the capability the retype unlocked (`()` had no
                        // `measure` field).
                        let Some(ctx) = node_ctx else {
                            return taffy::Size::ZERO;
                        };
                        let Some(measure) = ctx.measure.as_ref() else {
                            return taffy::Size::ZERO;
                        };
                        let reflow_width = known.width.or(match available.width {
                            taffy::AvailableSpace::Definite(w) => Some(w),
                            taffy::AvailableSpace::MinContent
                            | taffy::AvailableSpace::MaxContent => None,
                        });
                        let size = measure(openapp_widget::MeasureInput::new(
                            reflow_width,
                            known.height,
                        ))
                        .size;
                        taffy::Size {
                            width: size.width,
                            height: size.height,
                        }
                    },
                )
            },
        )
        .expect("compute_layout_with_measure on the retyped tree");

    // (4a) LEG 1 — the context closure was REACHED THROUGH the retyped
    // tree's `compute_layout_with_measure`.
    assert!(
        !calls.borrow().is_empty(),
        "P4.15.2 attach seam LEG 1: the measure closure stored in the \
         WindowNodeCtx node context was NEVER invoked by \
         compute_layout_with_measure — the retyped per-window tree cannot \
         carry/reach a node context (or the retype was faked as a \
         context-less alias)."
    );
    // It was invoked at the resolved content-box width (120).
    assert!(
        calls
            .borrow()
            .iter()
            .any(|w| matches!(w, Some(w) if (w - 120.0).abs() < EPS)),
        "P4.15.2 attach seam LEG 1: the context closure ran but never at \
         the resolved width 120.0 (recorded: {:?}).",
        calls.borrow()
    );

    // (4b) LEG 2 — the GENUINE effect: the node's RESOLVED size (what the
    // solve committed) equals the callback's returned Size. oracle(120) =
    // 3 lines => 30px tall, 120 wide.
    let resolved = taffy.layout(leaf).expect("resolved layout for the leaf");
    let expected = oracle(Some(120.0));
    assert!(
        (resolved.size.height - expected.height).abs() < EPS
            && (resolved.size.width - expected.width).abs() < EPS,
        "P4.15.2 attach seam LEG 2: the node's resolved size {:?} != the \
         context callback's returned Size {expected:?} — the measure result \
         did not flow back into the solve through the retyped tree.",
        resolved.size
    );
}
