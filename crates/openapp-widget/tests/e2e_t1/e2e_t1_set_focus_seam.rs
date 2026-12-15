//! **Card X2 — A1-06: `Runtime::set_focus` / `Runtime::blur` are the public
//! transition seam.** The only correct focus-move path was private
//! (`apply_focus_transition_pseudo_state`); the public surface exposed only the
//! bare `FocusManager::focus/blur` footgun (via `focus_mut`), which moves the
//! pointer WITHOUT the `:focus` pseudo bit / caret arm / paint+AX dirty. This
//! pins the sanctioned public seam: `set_focus(Some(id))` moves focus AND sets
//! the `:focus` bit; `blur()` clears both.
//!
//! # Driven through the real stack
//!
//! The seam is called on a live `Runtime`; observables are the production
//! `FocusManager::focused()` and the arena `pseudo_state_bits` read through
//! `Runtime::arena`.
//!
//! # Teeth (AP#18)
//!
//! Reverting the seam's `apply_focus_transition_pseudo_state` call back to a
//! bare `self.focus.focus(..)` moves the pointer but leaves the `:focus` bit
//! unset — the `assert_ne!` leg re-REDs. The `focused()` legs are the
//! non-vacuity control (they stay GREEN under the revert, proving the pointer
//! moved).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};

use crate::harness::{make_painter, on_main};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

struct TargetLeaf;
impl Renderable for TargetLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TargetLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 60.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TargetLeaf"
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn tick(runtime: &mut Runtime) {
    let mut painter = make_painter();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

#[test]
fn a1_06_set_focus_seam_routes_the_choke_point() {
    on_main(|| {
        let mut runtime = Runtime::new(win(9413));
        let target_id = runtime.arena_mut().insert(Box::new(TargetLeaf)).0;
        runtime.set_root(target_id);
        tick(&mut runtime);

        assert_eq!(
            runtime.arena().pseudo_state_bits(target_id) & pseudo::FOCUS,
            0,
            "precondition: no :focus bit before set_focus"
        );

        // ── Public seam: move focus. ──
        runtime.set_focus(Some(target_id));

        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(target_id),
            "set_focus(Some(id)) must move the focus pointer to the target"
        );
        let bits = runtime.arena().pseudo_state_bits(target_id);
        assert_ne!(
            bits & pseudo::FOCUS,
            0,
            "A1-06 BINDING: Runtime::set_focus must route the transition choke point so the target \
             gains its :focus pseudo bit (pseudo_state_bits = {bits:#010b}); a bare \
             FocusManager::focus would move the pointer but leave the bit unset"
        );

        // ── Public seam: blur. ──
        runtime.blur();

        assert!(
            runtime.focus().focused().is_none(),
            "blur() must clear the focus pointer"
        );
        assert_eq!(
            runtime.arena().pseudo_state_bits(target_id) & pseudo::FOCUS,
            0,
            "A1-06 BINDING: Runtime::blur must clear the target's :focus pseudo bit"
        );
    });
}
