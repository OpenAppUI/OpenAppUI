//! INTENTIONAL RED — Phase 5.8 StyleCascade, entry "node-opacity-channel".
//!
//! EXPECTED TO FAIL until phase5.8-StyleCascade <card: node-opacity-channel>
//! lands the net-new `Container::opacity(f32)` builder that surfaces a node's
//! group opacity through the EXISTING `openapp_widget::Widget::style_override()`
//! override channel.
//!
//! Registry: docs/build/phase5.8-StyleCascade/INDEX.md.
//!
//! ----------------------------------------------------------------------------
//! THE GAP (why this is RED today)
//! ----------------------------------------------------------------------------
//!
//! The per-node cascade resolver
//!   `openapp_style::cascade(parent, local)` (crates/openapp-style/src/cascade.rs:36)
//! resolves the RESET field `opacity` as
//!   `opacity: local.opacity.unwrap_or(1.0)`  (cascade.rs:86).
//! It reads the node's OWN `Style::opacity` overlay (an `Option<f32>`,
//! crates/openapp-style/src/style.rs:95) and falls back to `1.0` when the
//! node declares no override.
//!
//! The only way a node declares that overlay to the runtime is through
//!   `openapp_widget::Widget::style_override(&self) -> Option<&Style>`
//!   (crates/openapp-widget/src/widget.rs:106 — the trait default returns
//!   `None`).
//!
//! INVESTIGATION CONFIRMED: NO concrete production widget overrides
//! `Widget::style_override()`. The only `fn style_override(&self) -> Option<&Style>` in `src/`
//! are the trait default (widget.rs:106 -> `None`) and the `Box<dyn Widget>`
//! forward (widget.rs:1429). Every `fn style` in `openapp-widgets/src` is a
//! BUILDER method `pub fn style(mut self, style: Style) -> Self`
//! (button.rs:549, text_field.rs:568, text_area.rs:327, rich_text_field.rs:292,
//! rich_text_area.rs:339), NOT the trait override. Consequently, per
//! cascade.rs:86, a per-node cascade yields `computed.opacity == 1.0` for every
//! node today — so a node-group opacity-composite bracket would be a permanent
//! no-op. SOMETHING must declare a node's group opacity.
//!
//! CHOSEN CHANNEL (this card): a net-new `Container::opacity(f32)` builder
//! (crates/openapp-widgets/src/container.rs) that
//!   1. stores a `style: Style` field (default `Style::default()`),
//!   2. sets `self.style.opacity = Some(clamped)` (clamp to `[0.0, 1.0]`,
//!      mirroring `Image::opacity`, image.rs:208), and
//!   3. overrides `Widget::style_override(&self) -> Option<&Style>` to return
//!      `Some(&self.style)` (precedent: the StyledLeaf seam at
//!      crates/openapp-widget/tests/seam_14/seam_style_cursor_opt_in.rs:116-120).
//! No field migration this card: Container's discrete background/border/etc.
//! stay untouched; the stored `Style` carries ONLY `opacity`.
//!
//! ----------------------------------------------------------------------------
//! WHAT THIS ASSERTS (band-aid-immune — the genuine downstream observable)
//! ----------------------------------------------------------------------------
//!
//! It drives the PRODUCTION cascade path end-to-end and asserts the REAL
//! resolved opacity VALUE:
//!
//!   let c       = container().opacity(0.5);
//!   let local   = c.style_override();                         // production Widget::style_override channel
//!   let resolved = cascade(&ComputedStyle::root_default(),
//!                          local.unwrap_or(&Style::default()));
//!   assert_eq!(resolved.opacity, 0.5);               // the real cascaded value
//!
//! This is NOT a `Container` getter, NOT a trace, NOT a `NextWake`/return-value
//! proxy, NOT a paint-side flag. It reads `ComputedStyle::opacity` (an `f32`,
//! crates/openapp-style/src/computed.rs:77) produced by the production
//! `cascade()` resolver, consulting the node's overlay through the production
//! `Widget::style_override()` channel — exactly the bytes the runtime's per-node
//! resolver in `paint_subtree` (runtime.rs:9305,
//! `cascade(parent, widget.style_override().unwrap_or_default())`) would read before
//! bracketing the subtree in `push_layer`/`pop_layer`
//! (painter.rs:287/290 -> `save_layer_alpha_f`, skia/painter.rs:1638).
//!
//! ----------------------------------------------------------------------------
//! WHY IT IS RED FOR THE RIGHT REASON (runs + fails at the assertion)
//! ----------------------------------------------------------------------------
//!
//! `Container::opacity` does not exist on `main`. To keep this witness a
//! GENUINE downstream-assertion RED (it RUNS and fails at `assert_eq!`, NOT a
//! compile error), the file declares a LOCAL no-op extension-trait shim
//! `ContainerOpacityShimUntilPhase58` that supplies an `opacity(self, f32)`
//! method returning `self` UNCHANGED. So today:
//!   - `container().opacity(0.5)` compiles via the shim and is a NO-OP,
//!   - `Container::style()` is still the trait default `None`,
//!   - `local.unwrap_or(&Style::default())` therefore feeds `Style::default()`
//!     to `cascade()`, whose `opacity` is `None`,
//!   - `cascade(...).opacity == 1.0` (the `unwrap_or(1.0)` reset default),
//!   - `assert_eq!(1.0, 0.5)` FAILS — the genuine downstream value is wrong.
//!
//! GREENS ON THIS CARD ALONE: once execution lands the INHERENT
//! `Container::opacity(self, f32)`, Rust method resolution prefers the inherent
//! method over the imported trait method, so `container().opacity(0.5)` sets
//! `self.style.opacity = Some(0.5)`; the new `Widget::style_override()` override returns
//! `Some(&self.style)`; `cascade(...).opacity == 0.5`; the assertion passes.
//! The shim becomes inert dead code (it is removed / un-gated at execution per
//! the house idiom — see the DO-NOT line below).
//!
//! AP#18 (revert-replay): reverting EITHER the `self.style.opacity = Some(..)`
//! write in `Container::opacity` OR the `Widget::style_override()` override on Container
//! re-feeds `Style::default()` (opacity `None`) to `cascade()`, the resolver
//! falls back to `1.0`, and this test re-REDs — proving the production wiring,
//! not a band-aid, is what greens it.
//!
//! ----------------------------------------------------------------------------
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertion. It is an executable acceptance gate that is INTENTIONALLY RED on
//! `main` until phase5.8-StyleCascade lands the node-opacity-channel wiring.
//! At execution: remove the `ContainerOpacityShimUntilPhase58` shim trait + its
//! `use` so the call binds to the inherent `Container::opacity`, then this goes
//! GREEN with no other edit. (Read this banner before assuming the RED is a
//! broken test.)
//! ----------------------------------------------------------------------------

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets::{container, text};

use crate::common::on_main;

// Re-pointed by card `container-opacity`: a node's group opacity is no longer a
// `Style` overlay surfaced through `Widget::style_override()` and resolved by
// `cascade()`. `.opacity(..)` is the ordinary `Styled` property and the runtime
// composites the node's subtree as ONE layer at that alpha, so the downstream
// observable is the composited alpha itself — the `PushLayer { opacity }` the
// production paint walk records. The contract is unchanged: a Container
// declaring `.opacity(0.5)` resolves to a 0.5 group.

/// BEHAVIORAL value witness: a node's group opacity, declared via
/// `container().opacity(0.5)`, MUST reach the production paint walk and
/// composite the node's subtree as ONE layer at `0.5`.
///
/// Band-aid-immune: asserts the REAL recorded paint stream of a mounted
/// runtime — never a Container getter, trace, or return-value proxy.
#[test]
fn node_opacity_channel_cascade_resolves_to_half() {
    let layers: Vec<f32> = on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.subscribe_theme(Signal::new(Theme::light()));
        let w =
            rt.scope_run(|| Box::new(container().opacity(0.5).body(text("x"))) as Box<dyn Widget>);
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
    });
    assert_eq!(
        layers,
        vec![0.5],
        "node-opacity-channel: a Container declaring `.opacity(0.5)` must composite \
         its subtree as ONE group layer at 0.5; recorded layers {layers:?}"
    );
}
