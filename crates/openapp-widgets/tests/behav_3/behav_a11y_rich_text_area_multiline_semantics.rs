//! **RichTextArea × A11y (a11y-airtight) — multiline role + text semantics.**
//!
//! The `RichTextArea` sibling of `behav_a11y_text_area_multiline_semantics`.
//! Styling is DISPLAY-only, so the AX text runs carry the model plaintext. Pins
//! the multiline role, per-line runs, a consumer selection round-trip, the
//! IME-preedit + CANCEL republish, and the inbound `(run, character)` mapping.
//!
//! AP#18: reverting the role default to `AxRole::TextField` re-REDs the role /
//! run lookups; deleting `accessibility_text()` re-REDs the run/selection/IME
//! assertions.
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
use openapp_text::{Caret, RichStyle, StyledString, TextModelId};
use openapp_widget::{AxTextPosition, TextModelToken, Widget, WidgetApp};
use openapp_widgets::{rich_text_area, RichTextAreaHandle};

type Handle = RichTextAreaHandle<StyledString>;

const WIN: Size = Size {
    width: 640.0,
    height: 200.0,
};
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;
const INSIDE: Point = Point::new(30.0, 18.0);

fn mount(initial: &str) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = rich_text_area(StyledString::with_text(initial, RichStyle::plain()));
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

fn editor_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("RichTextArea publishes a MultilineTextInput node")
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

fn reassembled(update: &accesskit::TreeUpdate) -> String {
    run_ids(update)
        .iter()
        .filter_map(|id| {
            update
                .nodes
                .iter()
                .find(|(nid, _)| nid == id)
                .and_then(|(_, n)| n.value().map(str::to_string))
        })
        .collect()
}

fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

#[test]
fn publishes_multiline_role_and_per_line_runs() {
    on_main(|| {
        let (h, _handle) = mount("alpha\nbeta");
        let update = full_tree(&h);
        assert_eq!(
            editor_node(&update).role(),
            accesskit::Role::MultilineTextInput
        );
        assert_eq!(run_ids(&update).len(), 2, "one run per line");
        assert_eq!(reassembled(&update), "alpha\nbeta");
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("consumer accepts editor");
        assert!(node.supports_text_ranges());
    });
}

#[test]
fn selection_round_trips_through_the_consumer() {
    on_main(|| {
        let (h, handle) = mount("hello\nworld");
        handle.select(2..8); // "llo\nwo"
        let update = full_tree(&h);
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("consumer accepts editor");
        assert_eq!(node.text_selection().expect("selection").text(), "llo\nwo");
    });
}

#[test]
fn ime_preedit_reflects_then_cancel_reverts() {
    on_main(|| {
        let (mut h, handle) = mount("hi");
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
        assert_eq!(reassembled(&full_tree(&h)), "hi");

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
        assert!(
            reassembled(&full_tree(&h)).contains('中'),
            "runs reflect the live composition"
        );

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
        assert_eq!(reassembled(&full_tree(&h)), "hi", "cancel reverts the runs");
        assert_eq!(handle.text(), "hi");
    });
}

#[test]
fn inbound_at_selection_updates_the_bound_caret() {
    on_main(|| {
        let builder = rich_text_area(StyledString::with_text(
            "one\ntwo\nthree",
            RichStyle::plain(),
        ));
        let handle = builder.handle();
        let area = builder.build();
        area.probe()
            .install_caret(Caret::new(TextModelId::from_token(TextModelToken::new(1))));
        let boxed: Box<dyn Widget> = Box::new(area);

        // Drive the published AT route.
        let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(boxed);
        ax_fixture.selection(AxTextPosition::new(0, 1), AxTextPosition::new(1, 2));
        let caret = handle.caret().expect("caret installed");
        assert_eq!(
            caret.selection(),
            Some(1..6),
            "inbound selection maps to USV 1..6"
        );
        assert_eq!(caret.position_value().0, 6);
    });
}

#[test]
fn explicit_role_override_is_honored() {
    on_main(|| {
        let rta = rich_text_area(StyledString::with_text("x", RichStyle::plain()))
            .accessibility_role(openapp_a11y::AxRole::TextField)
            .accessibility_label("Legacy")
            .build();
        let node = crate::common::published_root_node(|| rta).expect("publishes");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::TextField,
            "explicit override wins"
        );
    });
}
