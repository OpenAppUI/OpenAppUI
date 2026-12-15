//! **C6 no-regression witness — dead `opacity: f32` field removal.**
//!
//! Phase 5.8 left a write-only `opacity: f32` field on `Container`: it was
//! assigned in `Container::new()` (`opacity: 1.0`) and in the `opacity()`
//! builder (`self.opacity = clamped;`) but NEVER read. The live, consumed path
//! is `self.style.opacity = Some(clamped)`, surfaced through the
//! `Widget::style_override()` override and resolved by the production per-node
//! `openapp_style::cascade()` resolver (cascade.rs:86 →
//! `opacity: local.opacity.unwrap_or(1.0)`). C6 deletes the dead field, its
//! `new()` initializer, and the builder mirror write.
//!
//! This witness PINS that the live opacity channel is intact AFTER the field is
//! gone: it drives `container().opacity(x)` through the SAME production cascade
//! path the runtime uses in `paint_subtree`
//! (runtime.rs: `cascade(parent, widget.style_override().unwrap_or_default())`) and
//! asserts the genuine downstream observable — the resolved
//! `ComputedStyle::opacity` value. It is band-aid-immune: it reads the cascaded
//! `f32` produced by `openapp_style::cascade`, never a Container getter, the
//! removed field, a trace, or a source string.
//!
//! AP#18 revert-replay: neuter the surviving live write in `Container::opacity`
//! (`self.style.opacity = Some(clamped);` → `self.style.opacity = None;`) and
//! the `mid` / `floor` assertions below re-RED — the cascade falls back to the
//! `1.0` reset default, proving these assertions pin the real wiring, not a
//! tautology. (`opaque_default` stays GREEN because `1.0` IS the default.)
//!
//! DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken these assertions.

// Re-pointed by card `container-opacity`: the group-opacity channel is no
// longer a `Style` overlay surfaced through `Widget::style_override()` and
// resolved by `cascade()` — `.opacity(..)` is the ordinary `Styled` property and
// the runtime composites the node's subtree as ONE layer at its resolved alpha.
// The observable is therefore that composited alpha, read off the recorded
// paint stream (`PushLayer { opacity }`); the contract is unchanged: a declared
// in-range opacity reaches it exactly, out-of-range values clamp, and an
// undeclared (or fully opaque) node composites no layer at all.

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets::{container, text, Container};

use crate::common::on_main;

/// The group-layer alphas the runtime composites for `c` wrapping a label,
/// read off the first recorded frame.
fn resolved_layers(build: fn() -> Container) -> Vec<f32> {
    on_main(move || {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.subscribe_theme(Signal::new(Theme::light()));
        let w = rt.scope_run(move || Box::new(build().body(text("x"))) as Box<dyn Widget>);
        let (root, _) = rt.insert_dyn_scoped(w);
        rt.set_root(root);
        let mut p = MockPainter::default();
        rt.tick(
            &[],
            Size {
                width: 200.0,
                height: 100.0,
            },
            &mut p,
        );
        p.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::PushLayer { opacity } => Some(*opacity),
                _ => None,
            })
            .collect()
    })
}

/// The one group alpha `c` composites at (`1.0` when it composites none).
fn resolved_opacity(build: fn() -> Container) -> f32 {
    let layers = resolved_layers(build);
    assert!(layers.len() <= 1, "at most one group layer, got {layers:?}");
    layers.first().copied().unwrap_or(1.0)
}

/// LIVE-PATH no-regression: a mid-range `.opacity(0.5)` still reaches the
/// runtime's composited group alpha (re-pointed by card `container-opacity`)
/// after the dead `opacity: f32` field is removed.
#[test]
fn container_opacity_mid_still_cascades_after_field_removal() {
    let resolved = resolved_opacity(|| container().opacity(0.5));
    assert_eq!(
        resolved, 0.5,
        "C6: after removing the dead `opacity: f32` field, `.opacity(0.5)` must \
         still resolve to group alpha == 0.5 as the runtime's composited \
         group alpha; got {resolved}"
    );
}

/// LIVE-PATH no-regression (band-aid-immune strengthener): a HIGH-but-valid
/// in-range opacity (0.9) resolves to exactly 0.9 — distinct from BOTH the
/// `1.0` reset default and the clamp ceiling. Unlike the above-ceiling
/// `opacity(4.0) -> 1.0` case (which collapses onto the default and so stays
/// GREEN under the AP#18 neuter), this value re-REDs under the neuter, pinning
/// that a declared in-range opacity actually flows through `style.opacity`.
#[test]
fn container_opacity_high_in_range_cascades_after_field_removal() {
    let resolved = resolved_opacity(|| container().opacity(0.9));
    assert_eq!(
        resolved, 0.9,
        "C6: `.opacity(0.9)` must resolve to group alpha == 0.9 \
         (a non-default, non-ceiling value) through the live cascade path; \
         got {resolved}"
    );
}

/// LIVE-PATH no-regression: the builder's `clamp(0.0, 1.0)` (the single source
/// of opacity-range safety on the cascade path) still pins an out-of-range
/// value down to the `[0.0, 1.0]` floor and reaches the resolved opacity. A
/// negative input clamps to `0.0`.
#[test]
fn container_opacity_clamps_below_floor_after_field_removal() {
    let resolved = resolved_opacity(|| container().opacity(-3.0));
    assert_eq!(
        resolved, 0.0,
        "C6: `.opacity(-3.0)` must clamp to 0.0 on the live cascade path \
         (the builder is the single opacity-range guard); got {resolved}"
    );
}

/// LIVE-PATH no-regression: an above-range value clamps to the `1.0` ceiling.
#[test]
fn container_opacity_clamps_above_ceiling_after_field_removal() {
    let resolved = resolved_opacity(|| container().opacity(4.0));
    assert_eq!(
        resolved, 1.0,
        "C6: `.opacity(4.0)` must clamp to 1.0 on the live cascade path; \
         got {resolved}"
    );
}

/// LIVE-PATH no-regression: a Container that declares NO opacity returns the
/// `None` overlay via the trait default and resolves to the `1.0` reset default
/// (cascade.rs:86) — byte-identical to the pre-removal `opacity: 1.0` field
/// init. This stays GREEN under the AP#18 neuter (it does not depend on the
/// live write), distinguishing the default path from the declared path.
#[test]
fn container_without_opacity_resolves_opaque_after_field_removal() {
    assert!(
        resolved_layers(container).is_empty(),
        "C6: a plain Container declaring no opacity composites NO group layer"
    );
    let resolved = resolved_opacity(container);
    assert_eq!(
        resolved, 1.0,
        "C6: a Container with no declared opacity must resolve to the 1.0 reset \
         default; got {resolved}"
    );
}
