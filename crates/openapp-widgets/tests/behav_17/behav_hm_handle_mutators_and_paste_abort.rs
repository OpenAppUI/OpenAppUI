//! Card **HM-handle-mutators-and-paste-abort** (P2/P3) — a PROGRAMMATIC handle
//! mutator (`set_text` / `clear` / `replace`) or a paste (⌘V) that lands DURING
//! an active IME composition must ABORT the composition before mutating.
//!
//! ## The bug (#6 / #7)
//!
//! Card **EM** settled the composition only on the BOUND `signal → field`
//! effect. A DIRECT `handle.set_text` / `handle.clear` / `handle.replace`, or a
//! ⌘V paste, mutates the model out from under a still-marked composition range —
//! leaving `composition_range()` dangling into the freshly-written text, so the
//! next IME event slices through it and corrupts the committed buffer.
//!
//! For the model-backed editors (`TextField` / `TextArea` / `RichTextField` /
//! `RichTextArea`) the observable is [`composition_range`] — after the mutator
//! it must be settled (`None`), never a dangling `Some(..)`.
//!
//! `CodeArea` is a G18 IME opt-out: its composition lives in a widget-side
//! preedit cell (the model is never marked), so the observable is
//! [`CodeAreaHandle::ime_composing_for_test`] — after the mutator the stale
//! preedit must be gone.
//!
//! ## Band-aid immunity (AP#15 / AP#18)
//!
//! Every assertion reads a REAL live observable — the model's
//! `composition_range()`, the committed plaintext via the handle, or the shared
//! preedit cell — never a source string. Compositions are driven through the
//! REAL `Runtime::dispatch_event` IME pipeline; pastes through a real
//! `UiEvent::KeyDown { ⌘V }` over a `MockClipboardBackend`.
//!
//! AP#18: neuter the `abort_composition()` call the fix adds to a handle mutator
//! / `do_paste`, and the matching editor's assertion goes RED (the marked range
//! / preedit survives the mutation).
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::StyledString;
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{code_area, rich_text_area, rich_text_field, text_area, text_field};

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
    static COUNTER: AtomicU64 = AtomicU64::new(0x4A11_0000);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

const KIND_NAME: [&str; 5] = [
    "text_field",
    "text_area",
    "rich_text_field",
    "rich_text_area",
    "code_area",
];

/// Type-erased driver over one mounted, focused editor of each kind. The
/// closures capture cloned handles that share the widget's live model / preedit
/// cell, so reads reflect events dispatched through the runtime.
struct Ed {
    /// The committed plaintext.
    text: Box<dyn Fn() -> String>,
    /// Whether an IME composition is in flight (model marked range for the
    /// model-backed editors; preedit cell for `CodeArea`).
    comp_active: Box<dyn Fn() -> bool>,
    /// `handle.set_text(_)`.
    set_text: Box<dyn Fn(&str)>,
    /// `handle.clear()` (or `set_text("")` for `CodeArea`).
    clear: Box<dyn Fn()>,
    /// `handle.replace(range, _)` (mapped to `handle.edit` for `CodeArea`).
    #[allow(clippy::type_complexity)]
    replace: Box<dyn Fn(Range<usize>, &str)>,
}

/// Mount one editor kind, focused, over an empty buffer. Returns the driving
/// runtime and a type-erased [`Ed`].
fn mount(kind: u8) -> (Runtime, Ed) {
    install_defaults();
    match kind {
        0 => {
            let b = text_field(openapp_text::GapBuffer::new()).auto_focus(true);
            let h = b.handle();
            let rt = mount_root_focused(Box::new(b.build()));
            (rt, ed_model_backed(h))
        }
        1 => {
            let b = text_area(openapp_text::GapBuffer::new()).auto_focus(true);
            let h = b.handle();
            let rt = mount_root_focused(Box::new(b.build()));
            (rt, ed_model_backed(h))
        }
        2 => {
            let b = rich_text_field(StyledString::new()).auto_focus(true);
            let h = b.handle();
            let rt = mount_root_focused(Box::new(b.build()));
            (rt, ed_model_backed(h))
        }
        3 => {
            let b = rich_text_area(StyledString::new()).auto_focus(true);
            let h = b.handle();
            let rt = mount_root_focused(Box::new(b.build()));
            (rt, ed_model_backed(h))
        }
        _ => {
            // CodeArea is not a builder + has no auto_focus; focus it by id.
            let widget = code_area(openapp_text::GapBuffer::new());
            let h = widget.handle();
            let mut rt = Runtime::new(next_win());
            let (id, _handle) = rt.insert_dyn_scoped(Box::new(widget));
            rt.set_root(id);
            rt.focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id));
            rt.layout(Size {
                width: 480.0,
                height: 240.0,
            });
            let h_text = h.clone();
            let h_comp = h.clone();
            let h_set = h.clone();
            let h_clear = h.clone();
            let h_replace = h.clone();
            (
                rt,
                Ed {
                    text: Box::new(move || h_text.text().with(str::to_owned)),
                    comp_active: Box::new(move || h_comp.ime_composing_for_test()),
                    set_text: Box::new(move |t| h_set.set_text(t)),
                    clear: Box::new(move || h_clear.set_text("")),
                    replace: Box::new(move |r, s| {
                        let _ = h_replace.replace(r, s);
                    }),
                },
            )
        }
    }
}

/// Insert `widget` as the focused root of a fresh runtime and lay it out. The
/// model-backed editors self-focus via `auto_focus(true)` at the layout tail.
fn mount_root_focused(widget: Box<dyn Widget>) -> Runtime {
    let mut rt = Runtime::new(next_win());
    let (id, _handle) = rt.insert_dyn_scoped(widget);
    rt.set_root(id);
    rt.layout(Size {
        width: 480.0,
        height: 240.0,
    });
    rt
}

/// Build an [`Ed`] over a model-backed editor handle (has `composition_range`,
/// `set_text`, `clear`, `replace`) via the uniform [`HandleFacade`].
fn ed_model_backed<H>(h: H) -> Ed
where
    H: HandleFacade + Clone + 'static,
{
    let h_text = h.clone();
    let h_comp = h.clone();
    let h_set = h.clone();
    let h_clear = h.clone();
    let h_replace = h;
    Ed {
        text: Box::new(move || h_text.text_of()),
        comp_active: Box::new(move || h_comp.comp_of()),
        set_text: Box::new(move |t| h_set.set_text_of(t)),
        clear: Box::new(move || h_clear.clear_of()),
        replace: Box::new(move |r, s| h_replace.replace_of(r, s)),
    }
}

/// Uniform facade over the four model-backed editor handles.
trait HandleFacade {
    fn text_of(&self) -> String;
    fn comp_of(&self) -> bool;
    fn set_text_of(&self, t: &str);
    fn clear_of(&self);
    fn replace_of(&self, r: Range<usize>, s: &str);
}

macro_rules! impl_handle_facade {
    ($ty:ty) => {
        impl HandleFacade for $ty {
            fn text_of(&self) -> String {
                self.text().with(str::to_owned)
            }
            fn comp_of(&self) -> bool {
                self.composition_range().is_some()
            }
            fn set_text_of(&self, t: &str) {
                self.set_text(t);
            }
            fn clear_of(&self) {
                self.clear();
            }
            fn replace_of(&self, r: Range<usize>, s: &str) {
                let _ = self.replace(r, s);
            }
        }
    };
}

impl_handle_facade!(openapp_widgets::TextFieldHandle<openapp_text::GapBuffer>);
impl_handle_facade!(openapp_widgets::TextAreaHandle<openapp_text::GapBuffer>);
impl_handle_facade!(openapp_widgets::RichTextFieldHandle<StyledString>);
impl_handle_facade!(openapp_widgets::RichTextAreaHandle<StyledString>);

/// Drive one IME composition into the focused editor, asserting it went active.
fn start_composition(rt: &mut Runtime, ed: &Ed, name: &str) {
    let _ = rt.dispatch_event(&ime_composition("ni"));
    SignalRuntime::flush();
    assert!(
        (ed.comp_active)(),
        "[{name}] precondition: an IME composition must be active before the mutator"
    );
}

// ── set_text aborts ────────────────────────────────────────────────────────
fn set_text_aborts(kind: u8) {
    let name = KIND_NAME[kind as usize];
    let (mut rt, ed) = mount(kind);
    start_composition(&mut rt, &ed, name);

    (ed.set_text)("x");
    SignalRuntime::flush();

    assert!(
        !(ed.comp_active)(),
        "[{name}] handle.set_text during composition must ABORT it — a surviving \
         marked range dangles into the freshly-written text (Card HM #6)"
    );
    assert_eq!(
        (ed.text)(),
        "x",
        "[{name}] the programmatic write must land consistently"
    );
}

// ── clear aborts ───────────────────────────────────────────────────────────
fn clear_aborts(kind: u8) {
    let name = KIND_NAME[kind as usize];
    let (mut rt, ed) = mount(kind);
    start_composition(&mut rt, &ed, name);

    (ed.clear)();
    SignalRuntime::flush();

    assert!(
        !(ed.comp_active)(),
        "[{name}] handle.clear during composition must ABORT it (Card HM #6)"
    );
    assert_eq!(
        (ed.text)(),
        "",
        "[{name}] clear must leave the buffer empty"
    );
}

// ── replace aborts ─────────────────────────────────────────────────────────
fn replace_aborts(kind: u8) {
    let name = KIND_NAME[kind as usize];
    let (mut rt, ed) = mount(kind);
    start_composition(&mut rt, &ed, name);

    // A `0..0` insert-via-replace is valid against the pre-composition (empty)
    // buffer the abort restores, so the fix's result is a clean `"X"`.
    (ed.replace)(0..0, "X");
    SignalRuntime::flush();

    assert!(
        !(ed.comp_active)(),
        "[{name}] handle.replace during composition must ABORT it (Card HM #6)"
    );
    assert_eq!(
        (ed.text)(),
        "X",
        "[{name}] a replace after the abort lands on the restored (composition-free) buffer"
    );
}

// ── paste aborts ───────────────────────────────────────────────────────────
fn paste_aborts(kind: u8) {
    let name = KIND_NAME[kind as usize];
    let (mut rt, ed) = mount(kind);
    start_composition(&mut rt, &ed, name);

    let _ = Clipboard::set_text("X");
    let _ = rt.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("v".to_string()),
            modifiers: primary(),
            repeat: false,
        }
        .build()
    });
    SignalRuntime::flush();

    assert!(
        !(ed.comp_active)(),
        "[{name}] a ⌘V paste during composition must ABORT the composition first \
         (Card HM #7) — otherwise the marked range / stale preedit dangles"
    );
    assert_eq!(
        (ed.text)(),
        "X",
        "[{name}] the paste must land the clipboard text on the composition-free buffer"
    );
}

// ── positive control: mutators OUTSIDE composition are unchanged ────────────
fn mutators_outside_composition_unchanged(kind: u8) {
    let name = KIND_NAME[kind as usize];

    // set_text with no composition.
    {
        let (_rt, ed) = mount(kind);
        assert!(!(ed.comp_active)(), "[{name}] no composition at rest");
        (ed.set_text)("hello");
        SignalRuntime::flush();
        assert_eq!((ed.text)(), "hello", "[{name}] set_text still writes");
        assert!(
            !(ed.comp_active)(),
            "[{name}] set_text introduces no marked range"
        );
    }
    // paste with no composition.
    {
        let (mut rt, ed) = mount(kind);
        let _ = Clipboard::set_text("pasted");
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("v".to_string()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            (ed.text)(),
            "pasted",
            "[{name}] paste outside composition still inserts the clipboard text"
        );
        assert!(
            !(ed.comp_active)(),
            "[{name}] paste introduces no marked range"
        );
    }
}

// ── per-kind test entry points (clipboard mock installed per body) ──────────

#[test]
fn set_text_aborts_composition_all_kinds() {
    on_main(|| {
        with_mock_backend(|| {
            for kind in 0u8..5 {
                set_text_aborts(kind);
            }
        });
    });
}

#[test]
fn clear_aborts_composition_all_kinds() {
    on_main(|| {
        with_mock_backend(|| {
            for kind in 0u8..5 {
                clear_aborts(kind);
            }
        });
    });
}

#[test]
fn replace_aborts_composition_all_kinds() {
    on_main(|| {
        with_mock_backend(|| {
            for kind in 0u8..5 {
                replace_aborts(kind);
            }
        });
    });
}

#[test]
fn paste_aborts_composition_all_kinds() {
    on_main(|| {
        with_mock_backend(|| {
            for kind in 0u8..5 {
                paste_aborts(kind);
            }
        });
    });
}

#[test]
fn mutators_outside_composition_unchanged_all_kinds() {
    on_main(|| {
        with_mock_backend(|| {
            for kind in 0u8..5 {
                mutators_outside_composition_unchanged(kind);
            }
        });
    });
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
