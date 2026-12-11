//! CARD F2a — BEHAVIORAL witness for the first-class flex-child builders on the
//! `Sizable` trait (`.fill()` / `.flex_grow()` / `.flex_shrink()` /
//! `.align_self()`) and their backing `LayoutStyle` fields (`flex_grow` /
//! `flex_shrink` / `align_self: Option<SelfAlign>`).
//!
//! **RED-first at HEAD.** Before F2a lands, `Sizable::fill` / `flex_grow` /
//! `align_self` and the `SelfAlign` enum DO NOT EXIST, so this file does not
//! COMPILE (unresolved `.fill()` / `openapp_widget::SelfAlign`) — RED for the
//! right reason. Once F2a adds the four default builders + the three
//! `LayoutStyle` fields + the `SelfAlign` re-export, it compiles and the
//! assertions drive the real builder → carrier → `layout_style()` path.
//!
//! The observable is genuine end-to-end: `.fill()` writes the three fields into
//! the widget's `sizing` carrier, and the EXISTING `Widget::layout_style()` hook
//! (delegating through `Sizable::into_layout_style` = `*self.sizing()`) surfaces
//! them — so this pins the WHOLE surface (builder → carrier → the runtime read
//! point), not just field presence.
//!
//! Card F2a is SURFACE-ONLY: the reconciler does not read these fields yet
//! (F2b), so no layout golden shifts — this test asserts the carrier state, not
//! a solved rect.

use openapp_widget::{SelfAlign, Sizable, Widget};
use openapp_widgets::container;

/// `.fill()` == `flex_grow(1.0) + flex_shrink(1.0) + align_self(Stretch)`, all
/// three surfacing through `Widget::layout_style()`.
#[test]
fn container_fill_sets_grow_shrink_and_stretch() {
    let c = container().fill();
    let ls = Widget::layout_style(&c);

    assert_eq!(
        ls.flex_grow,
        Some(1.0),
        "`.fill()` must set flex_grow = Some(1.0); got {:?}",
        ls.flex_grow
    );
    assert_eq!(
        ls.flex_shrink,
        Some(1.0),
        "`.fill()` must set flex_shrink = Some(1.0); got {:?}",
        ls.flex_shrink
    );
    assert_eq!(
        ls.align_self,
        Some(SelfAlign::Stretch),
        "`.fill()` must set align_self = Some(SelfAlign::Stretch); got {:?}",
        ls.align_self
    );
}

/// `.flex_grow(2.0)` sets ONLY the grow factor — the other two flex fields stay
/// `None` (the surgical single-field builder, not the compound `.fill()`).
#[test]
fn container_flex_grow_two_sets_only_grow() {
    let c = container().flex_grow(2.0);
    let ls = Widget::layout_style(&c);

    assert_eq!(
        ls.flex_grow,
        Some(2.0),
        "`.flex_grow(2.0)` must set flex_grow = Some(2.0); got {:?}",
        ls.flex_grow
    );
    assert_eq!(
        ls.flex_shrink, None,
        "`.flex_grow(2.0)` must NOT touch flex_shrink; got {:?}",
        ls.flex_shrink
    );
    assert_eq!(
        ls.align_self, None,
        "`.flex_grow(2.0)` must NOT touch align_self; got {:?}",
        ls.align_self
    );
}

/// The single-field `.flex_shrink()` / `.align_self()` builders each set their
/// one field and leave the rest untouched.
#[test]
fn container_flex_shrink_and_align_self_are_surgical() {
    let ls = Widget::layout_style(&container().flex_shrink(0.0));
    assert_eq!(ls.flex_shrink, Some(0.0));
    assert_eq!(ls.flex_grow, None);
    assert_eq!(ls.align_self, None);

    let ls = Widget::layout_style(&container().align_self(SelfAlign::Center));
    assert_eq!(ls.align_self, Some(SelfAlign::Center));
    assert_eq!(ls.flex_grow, None);
    assert_eq!(ls.flex_shrink, None);
}

/// The DEFAULT (no flex builder called) leaves all three fields `None` — the
/// F2a "unset == byte-identical to HEAD" invariant at the carrier level.
#[test]
fn container_default_leaves_flex_fields_none() {
    let ls = Widget::layout_style(&container());
    assert_eq!(ls.flex_grow, None);
    assert_eq!(ls.flex_shrink, None);
    assert_eq!(ls.align_self, None);
}
