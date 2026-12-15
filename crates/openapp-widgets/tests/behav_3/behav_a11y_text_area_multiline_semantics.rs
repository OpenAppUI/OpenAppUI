//! **TextArea × A11y (a11y-airtight) — multiline role + browse-mode text semantics.**
//!
//! Wave-2 fix for the P2 ledger bug: `TextArea` published the single-line
//! `TextField` role and had NO `accessibility_text()`, so VoiceOver announced a
//! one-line field with no caret / line / selection reporting. This pins, through
//! the REAL runtime publish + `accesskit_consumer`, that a `TextArea`:
//!
//!   1. publishes the **multiline** role (`Role::MultilineTextInput`);
//!   2. expands into one synthetic `TextRun` child PER LINE whose values
//!      reassemble the buffer byte-for-byte (breaks included);
//!   3. flips `supports_text_ranges` and round-trips a selection through the
//!      consumer's text engine;
//!   4. republishes coherently across **typing**, **programmatic set**, and an
//!      **IME preedit + CANCEL** (the composition lives in the model, so an
//!      empty-preedit cancel reverts the runs — the `da1961a98` revert leg);
//!   5. adopts an AT-driven `(run, character)` selection inbound.
//!
//! Band-aid-immune: every assertion reads the emitted `accesskit::TreeUpdate` /
//! the `accesskit_consumer` engine / the bound `Caret` — never a source string.
//!
//! AP#18 (verified at execution): reverting the role default in
//! `text_area.rs::accessibility()` back to `AxRole::TextField` re-REDs the role
//! + every `MultilineTextInput`-keyed lookup; deleting `accessibility_text()`
//! (trait default `None`) re-REDs the run / selection / IME assertions.
//!
//! DO NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_widgets::Accessible as _;
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{Caret, EditHistory, TextModelId};
use openapp_widget::{AxTextPosition, TextModelToken, Widget, WidgetApp};
use openapp_widgets::{text_area, TextAreaBuilder, TextAreaHandle};

type Model = EditHistory<openapp_text::GapBuffer>;
type Handle = TextAreaHandle<Model>;

const WIN: Size = Size {
    width: 640.0,
    height: 200.0,
};
/// Reserved synthetic-`TextRun` NodeId window `[2^62, 2^63)`.
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;
/// A point inside the first text line (for click-to-focus).
const INSIDE: Point = Point::new(30.0, 18.0);

// ── harness helpers ───────────────────────────────────────────────────────

fn mount(
    initial: &str,
    configure: impl FnOnce(TextAreaBuilder<Model>) -> TextAreaBuilder<Model>,
) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = configure(text_area(Model::new(openapp_text::GapBuffer::from(
        initial,
    ))));
    let handle = builder.handle();
    let area = builder.build();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The TextArea's published node (found by the multiline role).
fn editor_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("TextArea publishes a MultilineTextInput node")
        .1
}

fn run_ids(update: &accesskit::TreeUpdate) -> Vec<accesskit::NodeId> {
    editor_node(update)
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
        .collect()
}

fn node_of(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<&accesskit::Node> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .map(|(_, n)| n)
}

/// Reassemble the buffer from the run values, in line order.
fn reassembled(update: &accesskit::TreeUpdate) -> String {
    run_ids(update)
        .iter()
        .filter_map(|id| node_of(update, *id).and_then(|n| n.value().map(str::to_string)))
        .collect()
}

fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

// ══════════════════════════════════════════════════════════════════════════

#[test]
fn publishes_multiline_role_and_one_run_per_line() {
    on_main(|| {
        let (h, _handle) = mount("alpha\nbeta\ngamma", |b| b);
        let update = full_tree(&h);

        assert_eq!(
            editor_node(&update).role(),
            accesskit::Role::MultilineTextInput,
            "a TextArea must publish the MULTILINE text-input role"
        );
        let ids = run_ids(&update);
        assert_eq!(ids.len(), 3, "one synthetic TextRun child per line");
        assert_eq!(
            reassembled(&update),
            "alpha\nbeta\ngamma",
            "run values (breaks included) reassemble the buffer byte-for-byte"
        );
        // The consumer accepts the tree and exposes text ranges.
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("consumer accepts editor");
        assert!(
            node.supports_text_ranges(),
            "runs flip supports_text_ranges"
        );
        assert_eq!(node.document_range().text(), "alpha\nbeta\ngamma");
    });
}

#[test]
fn typing_republishes_fresh_runs() {
    on_main(|| {
        let (mut h, handle) = mount("", |b| b);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Pre-condition: empty single run.
        assert_eq!(reassembled(&full_tree(&h)), "");

        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "hi".into() }.build());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(handle.text(), "hi", "model took the keystrokes");
        assert_eq!(
            reassembled(&full_tree(&h)),
            "hi",
            "the republished runs carry the freshly typed text"
        );
    });
}

#[test]
fn programmatic_set_text_republishes_multiline_runs() {
    on_main(|| {
        let (h, handle) = mount("start", |b| b);
        assert_eq!(run_ids(&full_tree(&h)).len(), 1);

        handle.set_text("one\ntwo\nthree");
        // Let the set flow into the AX publish.
        let update = {
            let _ = &h;
            full_tree(&h)
        };

        assert_eq!(run_ids(&update).len(), 3, "runs grew to the new line count");
        assert_eq!(reassembled(&update), "one\ntwo\nthree");
    });
}

#[test]
fn ime_preedit_reflects_in_runs_then_cancel_reverts() {
    on_main(|| {
        let (mut h, handle) = mount("hi", |b| b);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        // Caret at start of line 0 after the focus click.
        let base = reassembled(&full_tree(&h));
        assert_eq!(base, "hi", "baseline runs == model");

        // Compose a CJK preedit — the composition-aware model splices it in.
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "中".into(),
            cursor: Some(("中".len(), "中".len())),
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let composing = reassembled(&full_tree(&h));
        assert!(
            composing.contains('中'),
            "the runs reflect the live composition (model incl. preedit); got {composing:?}"
        );
        assert_ne!(composing, base, "composition changed the published runs");

        // CANCEL the composition (empty preedit == reset → model reverts).
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            reassembled(&full_tree(&h)),
            "hi",
            "an IME cancel reverts the model → the runs return to the committed text"
        );
        assert_eq!(
            handle.text(),
            "hi",
            "the model itself reverted (no dangling preedit)"
        );
    });
}

#[test]
fn selection_round_trips_through_the_consumer() {
    on_main(|| {
        let (h, handle) = mount("hello\nworld", |b| b);
        // Select bytes 3..8 ("lo\nwo") — USV == byte for ASCII.
        handle.select(3..8);
        let update = full_tree(&h);

        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("consumer accepts editor");
        let sel = node.text_selection().expect("selection published");
        assert_eq!(
            sel.text(),
            "lo\nwo",
            "consumer reassembles exactly the selected slice"
        );
    });
}

#[test]
fn inbound_at_selection_updates_the_bound_caret() {
    on_main(|| {
        // Direct blanket call (no runtime): install a synthetic caret, then drive
        // the inbound hook through the `Box<dyn Widget>` forwarding blanket.
        let builder = text_area(Model::new(openapp_text::GapBuffer::from(
            "one\ntwo\nthree".to_string(),
        )));
        let handle = builder.handle();
        let area = builder.build();
        area.probe()
            .install_caret(Caret::new(TextModelId::from_token(TextModelToken::new(1))));
        let boxed: Box<dyn Widget> = Box::new(area);

        // anchor = line0 char1 (byte/USV 1); focus = line1 char2 (byte/USV 6).
        // Drive the published AT route.
        let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(boxed);
        ax_fixture.selection(AxTextPosition::new(0, 1), AxTextPosition::new(1, 2));
        let caret = handle.caret().expect("caret installed");
        assert_eq!(
            caret.selection(),
            Some(1..6),
            "inbound selection maps to USV 1..6"
        );
        assert_eq!(
            caret.position_value().0,
            6,
            "focus endpoint becomes the caret"
        );

        // Collapsed inbound selection clears the anchor.
        ax_fixture.selection(AxTextPosition::new(2, 0), AxTextPosition::new(2, 0));
        let caret = handle.caret().unwrap();
        assert_eq!(
            caret.selection(),
            None,
            "collapsed inbound selection clears the anchor"
        );
        assert_eq!(caret.position_value().0, 8, "caret at line-2 start (USV 8)");
    });
}

#[test]
fn explicit_role_override_is_honored() {
    on_main(|| {
        let ta = text_area(Model::new(openapp_text::GapBuffer::from("x".to_string())))
            .accessibility_role(openapp_a11y::AxRole::TextField)
            .accessibility_label("Legacy")
            .build();
        let node = crate::common::published_root_node(|| ta).expect("publishes");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::TextField,
            "an explicit .accessibility(TextField, …) override still wins over the multiline default"
        );
    });
}
