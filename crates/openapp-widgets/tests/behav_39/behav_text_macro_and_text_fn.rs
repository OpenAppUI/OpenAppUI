//! **`text!` macro + `text_fn` behavioral witnesses — the reactive
//! computed-text shorthand (`text.rs`).**
//!
//! `text!("Count: {}", count.get())` /
//! `text_fn(move || format!(..))` collapse the pervasive
//! `text(derived(move || format!(..)))` idiom. These witnesses pin the
//! two things the shorthand must preserve, driven through the REAL
//! `Runtime` arena paint path (no direct-paint shortcuts for the
//! reactive arm):
//!
//! 1. **Formatting:** the macro paints the SAME paragraph the equivalent
//!    `text(format!(..))` static widget paints (recorded `DrawParagraph`
//!    intrinsic width equality).
//! 2. **Reactivity (the load-bearing arm):** a `Signal` read inside the
//!    macro's arguments subscribes the label — `sig.set(longer)` marks
//!    the widget paint-dirty and the next tick re-paints the NEW string
//!    (strictly wider recorded paragraph). A shorthand that captured the
//!    string once (e.g. expanding to `text(format!(..))`) would paint
//!    the stale width and RED here. Same arm for `text_fn`.
//!
//! # AP#18 revert-replay
//!
//! - Re-point the macro expansion at `$crate::text(::std::format!(..))`
//!   (a static capture) → the reactive arms RE-RED (width never grows).
//! - Revert `text_fn`'s `MaybeSignal::computed` to
//!   `MaybeSignal::value(f())` → same RE-RED.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_text_macro_and_text_fn
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{text, text_fn};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 480.0,
    height: 120.0,
};

/// Prime the process-global `AccessibilityPreferences::signal()`
/// (the standard paint-body prerequisite; mirrors the dropdown witnesses).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount `w` as the runtime root (inside a column, the realistic shape)
/// and return the runtime.
fn mount<W: Widget + 'static>(rt_seed: u64, build: impl FnOnce() -> W) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    // phase7.3 (p7-3-06a-a3) made construction session-only; this harness
    // inserts the finished tree into ITS OWN runtime arena, so build the
    // tree under a pending-mode detached session (the sanctioned value-box
    // path — children box into the parent, no ambient-arena adoption).
    let root =
        openapp_widget::build_arena::paint_build(|| openapp_widgets::column().child(build()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    runtime
}

/// One frame; returns the widths of every recorded `DrawParagraph`.
fn tick_paragraph_widths(rt: &mut Runtime) -> Vec<f32> {
    let mut painter = MockPainter::new();
    rt.tick(&[], SURFACE, &mut painter);
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .collect()
}

/// The label's painted width this frame (the mounted column holds exactly
/// one text leaf, so the last recorded paragraph is the label).
fn label_width(rt: &mut Runtime) -> f32 {
    *tick_paragraph_widths(rt)
        .last()
        .expect("the text label must paint a paragraph")
}

/// 1 — formatting parity: `text!(..)` paints the same paragraph as the
/// equivalent static `text(format!(..))`.
#[test]
fn macro_formats_like_static_text() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut via_macro = mount(0x7E_01, || text!("Count: {} of {}", 7, 10));
                let mut via_static = mount(0x7E_02, || text(format!("Count: {} of {}", 7, 10)));
                let w_macro = label_width(&mut via_macro);
                let w_static = label_width(&mut via_static);
                assert!(
                    w_macro > 0.0,
                    "text! must paint a non-empty paragraph (got width {w_macro})",
                );
                assert!(
                    (w_macro - w_static).abs() < 0.5,
                    "text!(..) must paint the SAME formatted string the static \
                     text(format!(..)) paints — recorded paragraph widths {} vs {}.",
                    w_macro,
                    w_static,
                );
            });
        });
    });
}

/// 2 — the load-bearing arm: a signal read inside `text!` arguments
/// subscribes the label; `set` re-paints the NEW string on the next tick.
#[test]
fn macro_repaints_on_signal_change() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let label = Signal::new(String::from("ab"));
                let mut rt = mount(0x7E_03, {
                    let label = label.clone();
                    move || text!("{}", label.get())
                });

                let w_before = label_width(&mut rt);
                label.set(String::from("a considerably longer label string"));
                let w_after = label_width(&mut rt);

                assert!(
                    w_after > w_before + 10.0,
                    "text! reactivity: after label.set(<longer string>) the next \
                     tick must re-paint the NEW string (recorded paragraph width \
                     must grow: before {}, after {}). A static-capture expansion \
                     (text(format!(..)) evaluated once) REDs here (AP#18).",
                    w_before,
                    w_after,
                );
            });
        });
    });
}

/// 3 — `text_fn` carries the same reactive contract.
#[test]
fn text_fn_repaints_on_signal_change() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let count = Signal::new(1u32);
                let mut rt = mount(0x7E_04, {
                    let count = count.clone();
                    move || {
                        let count = count.clone();
                        text_fn(move || "x".repeat(count.get() as usize))
                    }
                });

                let w_before = label_width(&mut rt);
                count.set(24);
                let w_after = label_width(&mut rt);

                assert!(
                    w_after > w_before + 10.0,
                    "text_fn reactivity: count.set(24) must re-paint a 24-glyph \
                     string (width before {}, after {}). Reverting text_fn to a \
                     static capture REDs here (AP#18).",
                    w_before,
                    w_after,
                );
            });
        });
    });
}
