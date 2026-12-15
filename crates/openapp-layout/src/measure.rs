//! `MeasureFunc` helpers — the **Text-as-MeasureFunc** seam.
//!
//! This module is the `openapp-layout` half of the canonical text-reflow
//! contract: a text leaf does NOT get sized to its `BoxConstraints::max`
//! like a flex/grid child; instead it registers a Taffy *measure
//! function* that re-shapes the text at the constrained width and reports
//! the *reflowed* (wrapped) size: the Skia paragraph API serves as the Taffy
//! measure function for text widgets. The tracked
//! incomplete-migration debt is `docs/architectural_debt.md` Entry 4.
//!
//! # Why a callback, not a `taffy::*` signature (Q38)
//!
//! `openapp-layout` must stay text-engine-agnostic — it never depends on
//! `openapp-text` and never names a Skia type. The measure seam is
//! therefore expressed as a [`TextMeasure`] callback:
//! `Box<dyn Fn(MeasureInput) -> Measured>`. `openapp-widgets` populates the
//! callback (it owns the `openapp-text` `TextLayoutEngine`); this crate
//! only *drives* it through Taffy. Following the public API
//! discipline, no `taffy::*` appears in [`TextMeasure`] nor
//! in [`measure_text`]'s signature — only `openapp-geo` + primitive
//! types.
//!
//! # Node-context storage
//!
//! The callback is stored in a per-leaf Taffy **node context**
//! ([`MeasureCtx`]) via `new_leaf_with_context`, exactly as
//! the Entry-4 "Suggested migration" prescribes (`new_leaf_with_context /
//! set_node_context` + `compute_layout_with_measure`). The measure pass
//! runs on a self-contained single-leaf `taffy::TaffyTree<MeasureCtx>`
//! so it does not perturb the runtime's flex/grid
//! `TaffyTree<WindowNodeCtx>` tree (`MeasureCtx` here is
//! the structurally-identical unification target the per-window
//! `WindowNodeCtx` aligns toward);
//! the text leaf is the root of its own measure tree (one widget = one
//! reflow pass), which is the natural shape for a `Widget::layout`
//! intrinsic-size query.

use openapp_geo::{finitize_keep_inf, finitize_length, BoxConstraints, Size};

use crate::LayoutError;

/// Engine-agnostic text-measure callback: given the known dimensions
/// (`Some(w)` when Taffy resolved a definite width for the measure pass,
/// `None` for an unconstrained / max-content query), return the
/// size and optional shaped first baseline in `openapp-geo::Measured`.
///
/// **Input contract (FIX-4(1)):** the width arg is ALWAYS a valid wrap
/// budget — `Some(w)` implies `w >= 0.0` and `w.is_finite()`. A negative /
/// non-finite `max.width` is routed to the max-content query (`None`) by
/// `available_from_max`, and the value is additionally clamped at the
/// callback boundary, so an implementor never has to defend against a
/// negative or `NaN`/`Inf` width.
///
/// `openapp-widgets` builds this by closing over an `openapp-text`
/// `TextLayoutEngine` and calling
/// `TextLayoutEngine::layout(text, style, width).intrinsic_size()` (the
/// canonical sink the text MeasureFunc is specified to call). Keeping
/// the type as a plain `Fn(MeasureInput) -> Measured` is what keeps
/// `taffy::*` and `skia_safe::*` off this crate's public surface (Q38).
pub type TextMeasure = Box<dyn Fn(openapp_geo::MeasureInput) -> openapp_geo::Measured>;

/// Per-leaf Taffy node context holding the [`TextMeasure`] callback.
///
/// Stored on the text leaf via `new_leaf_with_context`; read back by
/// the `compute_layout_with_measure` closure in [`measure_text`] from
/// the `Option<&mut MeasureCtx>` Taffy threads through. This is the
/// concrete "store the callback in the per-leaf node context" mechanism
/// the text-measure seam prescribes — the callback never crosses a public signature
/// as a `taffy::*` type.
pub struct MeasureCtx {
    /// The width-reflow callback supplied by `openapp-widgets`.
    pub measure: TextMeasure,
}

/// Drive the text-measure seam: reflow a single text leaf at
/// the constrained width and return its laid-out [`Size`].
///
/// Builds a self-contained single-leaf `taffy::TaffyTree<MeasureCtx>`,
/// registers the leaf with [`MeasureCtx`] as its node context
/// (`new_leaf_with_context`), and resolves layout through
/// `compute_layout_with_measure`. The measure closure reads the callback
/// back from the per-leaf node context and calls it with the width Taffy
/// resolved for the measure pass:
///
/// - `known.width = Some(w)` — Taffy fixed the width (the constrained
///   case): reflow at exactly `w`.
/// - `known.width = None` + `available = Definite(w)` — measure at the
///   available width `w`.
/// - otherwise (`AvailableSpace::MinContent` / `MaxContent` /
///   unconstrained) — pass `None` so the callback returns the
///   max-content (single-line) size.
///
/// The returned `Size` is clamped through
/// [`BoxConstraints::constrain`] so callers get a constraint-honoring
/// result (the width is bounded by `c.max.width`; the *height* comes
/// from the reflow, so a narrow width yields a taller height — the reflow
/// invariant).
///
/// Per Q38 no `taffy::*` type appears in this signature — only
/// `openapp-geo` types + the engine-agnostic [`TextMeasure`].
pub fn measure_text(constraints: BoxConstraints, measure: TextMeasure) -> Size {
    // FIX-2 — the infallible §6.2 entry point delegates to the checked
    // path and SWALLOWS any LayoutError into the constrained default size,
    // preserving the pre-FIX-2 back-compat contract (never panics, always
    // a finite Size). `LayoutCtxExt::measure_text` keeps calling this.
    //
    // FIX-4(2) — the error fallback is FINITIZED. The only errors are
    // `ConstraintViolation`s for non-finite `min`/`max` inputs;
    // `BoxConstraints::constrain` preserves a `+Inf` lower bound (its own
    // sanitize only rejects `NaN`/negative), so `constrain(default)` could
    // itself return a `+Inf` dimension for a `min == +Inf` constraint.
    // Collapse any non-finite fallback dimension to `0.0` so the infallible
    // entry point's "always returns a finite Size" contract holds even for
    // the rejected/malformed-constraint path.
    measure_text_checked(constraints, measure).unwrap_or_else(|_| {
        let fb = constraints.constrain(Size::default());
        Size {
            width: finitize_length(fb.width),
            height: finitize_length(fb.height),
        }
    })
}

/// **FIX-2 — checked text measure.** The Result-returning
/// twin of [`measure_text`]. Validates the inbound constraints (finite
/// `min`/`max`) up front, returning [`LayoutError::ConstraintViolation`]
/// for a non-finite value; an underlying taffy failure is wrapped via
/// `format!("{e:?}")` into [`LayoutError::Taffy`] (the foreign type never
/// crosses this signature — Q38). On success the returned `Size` is
/// byte-identical to [`measure_text`] (the reflow-height invariant is
/// preserved: WIDTH bounded to `[min.width, max.width]`, HEIGHT floored at
/// `min.height` but NEVER ceilinged at `max.height`).
///
/// Note: a non-finite `max.width` is NOT a constraint violation here — an
/// infinite width is the documented "no wrap budget → single-line /
/// max-content" query (see `available_from_max`); only `NaN` / infinite
/// `min` and a `NaN` `max` are rejected.
pub fn measure_text_checked(
    constraints: BoxConstraints,
    measure: TextMeasure,
) -> Result<Size, LayoutError> {
    validate_measure_constraints(constraints)?;

    // This temporary tree contains exactly one text leaf. Avoid reserving
    // Taffy's default sixteen nodes on every measurement.
    let mut taffy: taffy::TaffyTree<MeasureCtx> = taffy::TaffyTree::with_capacity(1);

    // The leaf carries `Auto` sizing so Taffy asks the measure function
    // for the node's size rather than forcing `Length(c.max)` (the
    // pre-§6.2 sizing that made text never reflow). The parent measure
    // tree's available space is the inbound `max`; a definite width
    // narrower than the text's single-line width forces the wrap.
    let leaf_style = taffy::Style {
        size: taffy::Size {
            width: taffy::Dimension::auto(),
            height: taffy::Dimension::auto(),
        },
        ..Default::default()
    };

    // FIX-4(3): this `Err` arm is UNREACHABLE with taffy 0.7.7 —
    // `new_leaf_with_context` on a fresh tree is infallible by construction
    // (it only allocates a slot). The wrap-into-`LayoutError::Taffy` is the
    // forward-correct shape for the Q38 no-foreign-type boundary; it is an
    // EQUIVALENT mutant target (no test can drive it without a taffy bug), so
    // it is deliberately NOT covered. Keeping the `?` keeps the signature
    // honest and panic-free if a future taffy makes leaf creation fallible.
    let leaf = taffy
        .new_leaf_with_context(leaf_style, MeasureCtx { measure })
        .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;

    // `max.width` is the wrap budget. A finite width forces the reflow;
    // an infinite/huge width yields the single-line (max-content) size.
    let avail = taffy::Size {
        width: available_from_max(constraints.max.width),
        height: available_from_max(constraints.max.height),
    };

    // THE §6.2 SEAM: `compute_layout_with_measure` drives the measure
    // closure, which reads the `TextMeasure` callback back out of the
    // per-leaf `MeasureCtx` node context and reflows the text at the
    // width Taffy resolved.
    solve_measured(
        &mut taffy,
        leaf,
        avail,
        |known: taffy::Size<Option<f32>>,
         available: taffy::Size<taffy::AvailableSpace>,
         _node: taffy::NodeId,
         node_ctx: Option<&mut MeasureCtx>,
         _style: &taffy::Style|
         -> taffy::Size<f32> {
            let Some(ctx) = node_ctx else {
                // Non-text leaf (no context) — report zero so it sizes
                // to its style, matching Taffy's default measure.
                return taffy::Size::ZERO;
            };
            // Resolve the width to reflow at: prefer Taffy's known
            // width; else the definite available width; else None
            // (max-content / single-line).
            //
            // FIX-4(1) boundary guard: the width handed to the UNTRUSTED
            // callback is sanitized to `>= 0.0` and finite. `available_from_max`
            // already routes a negative / non-finite `max` to `MaxContent`
            // (so `available.width` is never `Definite(neg)`), but Taffy can
            // in principle resolve a `known.width`; clamping here makes the
            // `TextMeasure` contract ("`Some(w)` ⇒ `w >= 0.0`") airtight
            // regardless of how Taffy resolved the measure pass.
            let reflow_width = known.width.or(definite_width(available.width)).map(|w| {
                if w.is_finite() && w >= 0.0 {
                    w
                } else {
                    0.0
                }
            });
            let size =
                (ctx.measure)(openapp_geo::MeasureInput::new(reflow_width, known.height)).size;
            taffy::Size {
                width: size.width,
                height: size.height,
            }
        },
    )
    // FIX-4(3): like the leaf-creation arm above, this `Err` is
    // UNREACHABLE with taffy 0.7.7 — a single-leaf measure tree cannot
    // produce a cycle or a malformed-tree error, so `compute_layout_with_measure`
    // is infallible here. EQUIVALENT mutant target — deliberately NOT
    // covered; the wrap keeps the Q38 boundary + never-panic contract.
    .map_err(|e| LayoutError::Taffy(format!("{e:?}")))?;

    let laid = taffy.layout(leaf).copied().unwrap_or(taffy::Layout::new());

    // P4.13 DEFECT A (lossy height clamp): per ARCH §6.2 a text leaf's
    // HEIGHT comes from the *reflow*, not the height budget. The blanket
    // `constraints.constrain(..)` ceilings the genuine shaped height down to
    // `max.height`; once the flex-shrink crush re-feeds a too-small height as
    // `max.height`, that truncates the real shaped height and body text
    // collapses to 0/1/4px. So bound WIDTH to `[min.width, max.width]` (the
    // wrap budget legitimately bounds width) but take the reflowed HEIGHT
    // as-is, only FLOORING it at `min.height` — never CEILING at `max.height`.
    //
    // `finitize_keep_inf` mirrors `BoxConstraints::constrain`'s never-panic contract
    // for the inbound CONSTRAINT bounds: NaN/negative collapses to 0.0. A
    // `+Inf` `max` is preserved here because an infinite `max` is the legal
    // "no wrap budget → max-content" query (the upper-width clamp is applied
    // conditionally below so an infinite `max.width` is simply "no ceiling").
    // FIX-4(2) / A2-09 — the OUTPUT guard for the UNTRUSTED reflowed `Size`
    // read back off `taffy::Layout`. The callback is `openapp-widgets`' text
    // engine, but the §6.2 seam treats its result as untrusted: any non-finite
    // reflow dimension (`+Inf`/`-Inf`/`NaN`) collapses to the supplied finite
    // `fallback` (the sanitized `min` for that axis). Unlike `finitize_keep_inf`, this
    // rejects `+Inf` too — the old `sanitize` PRESERVED a `+Inf` reflow height
    // (floor-only `.max(min_h)` kept it) and a `+Inf` reflow width under an
    // infinite `max.width` (no ceiling), leaking a non-finite `Size` to the
    // caller. FINITE values pass through unchanged, so the §6.2 floor-only /
    // no-ceiling semantics are untouched for the real (always-finite) skia
    // callback. The guard is the shared SSOT `openapp_geo::finite_or`.
    use openapp_geo::finite_or;
    let min_w = finitize_keep_inf(constraints.min.width);
    let min_h = finitize_keep_inf(constraints.min.height);

    // Reflowed dimensions, made finite first (non-finite → the min floor for
    // that axis, a guaranteed-finite value since `min` was validated finite).
    let reflow_w = finite_or(laid.size.width, min_w).max(0.0);
    let reflow_h = finite_or(laid.size.height, min_h).max(0.0);

    // WIDTH is BOUNDED by the wrap budget `[min.width, max.width]`. The upper
    // bound is applied ONLY when `max.width` is finite — an infinite
    // `max.width` (the max-content query) imposes NO width ceiling (it would
    // otherwise be `+Inf`, a no-op clamp anyway, but guarding keeps the value
    // provably finite). A malformed `max < min` floors the upper bound at
    // `min_w`, so the bounded width still contracts to `min_w` (never panics).
    let width = if constraints.max.width.is_finite() {
        let max_w = finitize_keep_inf(constraints.max.width).max(min_w);
        reflow_w.clamp(min_w, max_w)
    } else {
        reflow_w.max(min_w)
    };

    // HEIGHT: floor at `min`, NO ceiling at `max` — the reflow IS the height
    // (the §6.2 invariant). `reflow_h` is already finite.
    let height = reflow_h.max(min_h);

    Ok(Size { width, height })
}

/// FIX-2 — validate the constraints feeding the checked text-measure path.
/// `NaN` / infinite `min` (both axes) and a `NaN` `max` are rejected with
/// [`LayoutError::ConstraintViolation`]. An INFINITE `max` is permitted (it
/// is the documented "no wrap budget → single-line / max-content" query —
/// see [`available_from_max`]), so only `max.is_nan()` is rejected there.
fn validate_measure_constraints(c: BoxConstraints) -> Result<(), LayoutError> {
    let finite_checks = [("min.width", c.min.width), ("min.height", c.min.height)];
    for (field, v) in finite_checks {
        if !v.is_finite() {
            return Err(LayoutError::ConstraintViolation(format!(
                "non-finite text-measure constraint {field} = {v}"
            )));
        }
    }
    let nan_checks = [("max.width", c.max.width), ("max.height", c.max.height)];
    for (field, v) in nan_checks {
        if v.is_nan() {
            return Err(LayoutError::ConstraintViolation(format!(
                "NaN text-measure constraint {field}"
            )));
        }
    }
    Ok(())
}

/// **The one compute entry of the `openapp-layout` bridge.** Every
/// solve this crate runs — such as the text measure ([`crate::measure_text`])
/// — goes through here with its leaf measure. Before taffy 0.11 taffy runs a
/// measured leaf through its own leaf algorithm (`compute_leaf_layout`: style
/// sizes, min/max clamps, padding + border around the measured content); from
/// 0.11 the callback IS the leaf algorithm and its output is taken literally,
/// so this function runs `measure` inside `taffy::compute_leaf_layout` — the
/// version drift lives here and nowhere else in the crate. The calc resolver
/// is taffy's own default (`0.0`, what `TaffyTree::compute_layout` passes):
/// the bridge never emits a `calc()` length (taffy's `calc` feature is off).
pub(crate) fn solve_measured<Ctx, M>(
    tree: &mut taffy::TaffyTree<Ctx>,
    node: taffy::NodeId,
    available: taffy::Size<taffy::AvailableSpace>,
    mut measure: M,
) -> Result<(), taffy::TaffyError>
where
    M: FnMut(
        taffy::Size<Option<f32>>,
        taffy::Size<taffy::AvailableSpace>,
        taffy::NodeId,
        Option<&mut Ctx>,
        &taffy::Style,
    ) -> taffy::Size<f32>,
{
    tree.compute_layout_with_measure(node, available, |inputs, node, ctx, style| {
        taffy::compute_leaf_layout(
            inputs,
            style,
            |_, _| 0.0,
            |known, available| measure(known, available, node, ctx, style),
        )
    })
}

/// Map a `BoxConstraints` max dimension to a Taffy `AvailableSpace`.
///
/// A finite, NON-NEGATIVE value is a legitimate wrap budget → `Definite`
/// (`0.0` is a valid zero budget). Anything else — `+Inf`/`-Inf`, `NaN`, or
/// a finite NEGATIVE budget — is `MaxContent` (no wrap budget → single-line /
/// max-content shaping).
///
/// FIX-4(1): the `>= 0.0` guard is load-bearing. Without it a finite-negative
/// `max.width` flowed through as `Definite(neg)` and the negative width
/// reached the untrusted [`TextMeasure`] callback verbatim (a nonsensical,
/// out-of-domain wrap budget). Routing a negative budget to `MaxContent`
/// means the callback is asked with `None`, upholding the [`TextMeasure`]
/// contract that the width arg is always `>= 0.0`.
fn available_from_max(max: f32) -> taffy::AvailableSpace {
    if max.is_finite() && max >= 0.0 {
        taffy::AvailableSpace::Definite(max)
    } else {
        taffy::AvailableSpace::MaxContent
    }
}

/// Extract a definite width from an `AvailableSpace`, or `None` for the
/// `MinContent` / `MaxContent` intrinsic passes.
fn definite_width(space: taffy::AvailableSpace) -> Option<f32> {
    match space {
        taffy::AvailableSpace::Definite(w) => Some(w),
        taffy::AvailableSpace::MinContent | taffy::AvailableSpace::MaxContent => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A measure callback that reports a taller size as the width
    /// shrinks (the reflow shape) drives `measure_text` to return the
    /// taller height under a narrow width constraint — the reflow
    /// invariant, exercised without a real text engine.
    #[test]
    fn measure_text_reports_reflowed_height_under_narrow_width() {
        // Fake reflow: at width >= 100 the text is one 10px line; below
        // 100 it wraps to two 20px lines.
        let measure: TextMeasure = Box::new(move |input: openapp_geo::MeasureInput| {
            let w = input.width;
            let size = {
                match w {
                    Some(width) if width < 100.0 => Size {
                        width,
                        height: 20.0,
                    },
                    _ => Size {
                        width: 100.0,
                        height: 10.0,
                    },
                }
            };
            openapp_geo::Measured::new(size)
        });
        let narrow = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 50.0,
                height: 1000.0,
            },
        };
        let size = measure_text(narrow, measure);
        assert!(
            (size.height - 20.0).abs() < 0.01,
            "narrow width must yield the reflowed (taller) height, got {}",
            size.height
        );
        assert!(
            size.width <= 50.0,
            "width must honor the max constraint, got {}",
            size.width
        );
    }

    /// An unconstrained (infinite) width yields the single-line
    /// (max-content) height.
    #[test]
    fn measure_text_reports_single_line_at_infinite_width() {
        let measure: TextMeasure = Box::new(move |input: openapp_geo::MeasureInput| {
            let w = input.width;
            let size = {
                match w {
                    Some(width) if width < 100.0 => Size {
                        width,
                        height: 20.0,
                    },
                    _ => Size {
                        width: 100.0,
                        height: 10.0,
                    },
                }
            };
            openapp_geo::Measured::new(size)
        });
        let wide = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: f32::INFINITY,
                height: f32::INFINITY,
            },
        };
        let size = measure_text(wide, measure);
        assert!(
            (size.height - 10.0).abs() < 0.01,
            "infinite width must yield the single-line height, got {}",
            size.height
        );
    }
}
