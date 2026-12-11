//! Card **EM-external-mutation-during-composition** (P2) — a `Signal` write
//! that lands DURING an active IME composition must not corrupt the committed
//! text.
//!
//! ## The bug (#11)
//!
//! Each `*_bound` constructor installs a `signal → field` `root_effect` that,
//! on an external `value` write, calls `handle.set_text(&v)` —
//! `replace(0..len, v)`. During an active composition the model still holds a
//! **marked composition range**; `replace` clamps that marker to the new
//! content instead of clearing it, so `composition_range()` is left pointing
//! into the freshly-written (stale) text. The NEXT IME event — a real commit,
//! or the OS clearing its preedit — then slices through that dangling range and
//! DELETES / REPLACES bytes of the committed text (`"external"` → `"ternal"`).
//!
//! ## The witnesses (band-aid-immune, real observables — never source strings)
//!
//! * `composition_range()` — the model's marked range. After the external
//!   write it must be settled (`None`), never a dangling `Some(..)`.
//! * The COMMITTED plaintext after a trailing empty-preedit (the OS clearing
//!   its composition, unaware the framework already reconciled). With a
//!   dangling range this deletes the head of `"external"`; with the range
//!   settled it is an inert no-op. This arm is **caret-independent** — the
//!   fixed path simply skips the revert (`composition_range` already `None`).
//!
//! Both witnesses are driven through the REAL `Runtime::dispatch_event`
//! pipeline (`UiEvent::ImeComposition` / `ImeCommit`) against mounted, focused
//! `*_bound` widgets — the production IME path, not a hand-poked model.
//!
//! ## AP#18
//!
//! Neuter the fix — drop the `handle.abort_composition()` cancel from any of
//! the three `signal → field` effects (`text_field.rs` /
//! `rich_text_field.rs` / `rich_text_area.rs`) — and
//! `composition_range()` stays `Some(0..2)` after the external write while the
//! trailing empty-preedit corrupts the model to `"ternal"`: both assertions
//! go RED for that widget kind.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    rich_text_area_bound, rich_text_field_bound, text_area_bound, text_field_bound,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A fresh, never-reused non-zero window id (isolates each mounted runtime).
fn next_win() -> WindowId {
    static COUNTER: AtomicU64 = AtomicU64::new(0x5EED_0000);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

fn mount_focused(widget: Box<dyn Widget>) -> Runtime {
    install_defaults();
    let mut runtime = Runtime::new(next_win());
    let (id, _handle) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 160.0,
    });
    runtime
}

/// Type-erased readers of one mounted bound widget's live model state.
struct Readers {
    text: Box<dyn Fn() -> String>,
    comp: Box<dyn Fn() -> Option<Range<usize>>>,
}

/// Mount one of the four bound constructors (0 = text_field, 1 =
/// rich_text_field, 2 = rich_text_area, 3 = text_area), focused, bound to `sig`.
fn mount_bound(kind: u8, sig: Signal<String>) -> (Runtime, Readers) {
    match kind {
        0 => {
            let b = text_field_bound(sig).auto_focus(true);
            let h = b.handle();
            let hc = h.clone();
            let rt = mount_focused(Box::new(b.build()));
            (
                rt,
                Readers {
                    text: Box::new(move || h.text().with(str::to_owned)),
                    comp: Box::new(move || hc.composition_range()),
                },
            )
        }
        1 => {
            let b = rich_text_field_bound(sig).auto_focus(true);
            let h = b.handle();
            let hc = h.clone();
            let rt = mount_focused(Box::new(b.build()));
            (
                rt,
                Readers {
                    text: Box::new(move || h.text().with(str::to_owned)),
                    comp: Box::new(move || hc.composition_range()),
                },
            )
        }
        2 => {
            let b = rich_text_area_bound(sig).auto_focus(true);
            let h = b.handle();
            let hc = h.clone();
            let rt = mount_focused(Box::new(b.build()));
            (
                rt,
                Readers {
                    text: Box::new(move || h.text().with(str::to_owned)),
                    comp: Box::new(move || hc.composition_range()),
                },
            )
        }
        _ => {
            let b = text_area_bound(sig).auto_focus(true);
            let h = b.handle();
            let hc = h.clone();
            let rt = mount_focused(Box::new(b.build()));
            (
                rt,
                Readers {
                    text: Box::new(move || h.text().with(str::to_owned)),
                    comp: Box::new(move || hc.composition_range()),
                },
            )
        }
    }
}

const KIND_NAME: [&str; 4] = [
    "text_field_bound",
    "rich_text_field_bound",
    "rich_text_area_bound",
    "text_area_bound",
];

/// Core scenario, run per widget kind + per adversarial preedit:
///  1. compose `preedit` (marked composition becomes active),
///  2. external `value.set("external")` mid-composition + pump,
///  3. the OS clears its preedit (trailing empty `ImeComposition`).
///
/// Asserts the model never corrupts: the marked range settles and `"external"`
/// survives intact.
fn assert_no_corruption(kind: u8, preedit: &str) {
    let name = KIND_NAME[kind as usize];
    let sig = Signal::new(String::new());
    let (mut rt, r) = mount_bound(kind, sig.clone());

    // 1. Start an IME composition — a marked preedit now lives in the model.
    let _ = rt.dispatch_event(&ime_composition(preedit));
    SignalRuntime::flush();
    assert!(
        (r.comp)().is_some(),
        "[{name}/{preedit:?}] precondition: the IME composition must be active \
         (a marked preedit range) before the external write"
    );
    assert_eq!(
        (r.text)(),
        preedit,
        "[{name}/{preedit:?}] precondition: the preedit is shown in the model"
    );

    // 2. External write to the bound Signal MID-COMPOSITION.
    sig.set("external".to_string());
    SignalRuntime::flush();

    // The external write must NOT leave the marked range dangling into the
    // freshly-written text: it settles (composition cleanly cancelled) and the
    // model reflects the external value.
    assert_eq!(
        (r.comp)(),
        None,
        "[{name}/{preedit:?}] an external write during composition must settle the marked \
         range (Card EM #11) — a dangling Some(..) points into the overwritten text and \
         corrupts the next IME event"
    );
    assert_eq!(
        (r.text)(),
        "external",
        "[{name}/{preedit:?}] the external write must land consistently"
    );

    // 3. DETERMINISTIC, caret-independent corruption witness: the OS IME (still
    // believing a composition is live) clears its preedit. A dangling range
    // makes this delete the head of "external"; a settled range makes it inert.
    let _ = rt.dispatch_event(&ime_composition(""));
    SignalRuntime::flush();
    assert_eq!(
        (r.text)(),
        "external",
        "[{name}/{preedit:?}] a trailing empty-preedit (OS composition clear) must not \
         corrupt the committed text"
    );
    assert_eq!(
        (r.comp)(),
        None,
        "[{name}/{preedit:?}] the marked range stays settled after the OS clears its preedit"
    );
}

/// Adversarial preedits — the historical IME bug triggers. A 2-byte ASCII
/// preedit (`"ni"`) is the canonical dangling-range case; the multibyte ones
/// exercise the char-boundary clamp inside `replace`.
const PREEDITS: &[&str] = &[
    "ni",   // ASCII pinyin (the classic 2-byte marked range)
    "中",   // CJK ideograph (3 bytes)
    "😀",   // astral emoji (4 bytes, UTF-16 surrogate pair)
    "にほ", // multi-cluster CJK preedit
    "é",    // combining acute (2 bytes)
];

#[test]
fn text_field_external_write_during_composition_no_corruption() {
    on_main(|| {
        for &p in PREEDITS {
            assert_no_corruption(0, p);
        }
    });
}

#[test]
fn rich_text_field_external_write_during_composition_no_corruption() {
    on_main(|| {
        for &p in PREEDITS {
            assert_no_corruption(1, p);
        }
    });
}

#[test]
fn rich_text_area_external_write_during_composition_no_corruption() {
    on_main(|| {
        for &p in PREEDITS {
            assert_no_corruption(2, p);
        }
    });
}

// Card EM council fix: text_area_bound was omitted from the original EM fix +
// test (it is a full IME-model widget whose signal->field sync `set_text`s
// exactly the marked composition range). This arm pins that gap closed.
#[test]
fn text_area_external_write_during_composition_no_corruption() {
    on_main(|| {
        for &p in PREEDITS {
            assert_no_corruption(3, p);
        }
    });
}

/// Positive control: an external `Signal` write OUTSIDE any composition still
/// updates the field, and leaves no marked range. Guards against a fix that
/// over-broadly suppresses the `signal → field` direction.
#[test]
fn external_write_outside_composition_still_updates_all_kinds() {
    on_main(|| {
        for kind in 0u8..4 {
            let name = KIND_NAME[kind as usize];
            let sig = Signal::new("hello".to_string());
            let (_rt, r) = mount_bound(kind, sig.clone());
            SignalRuntime::flush();
            assert_eq!((r.comp)(), None, "[{name}] no composition active at rest");

            sig.set("world".to_string());
            SignalRuntime::flush();
            assert_eq!(
                (r.text)(),
                "world",
                "[{name}] an external write outside composition must update the field"
            );
            assert_eq!(
                (r.comp)(),
                None,
                "[{name}] an ordinary external write introduces no marked range"
            );
        }
    });
}
