//! **P4.10-fix1 — Behavioral keyboard navigation test (Sub-deliverable E).**
//!
//! The pre-fix1 Tree widget at `crates/openapp-widgets/src/tree/widget.rs`
//! handles `Key::ArrowUp` / `Key::ArrowDown` / `Key::ArrowLeft` /
//! `Key::ArrowRight` in `Widget::handle`'s `KeyDown` arm (the four
//! keyboard navigation arms at the spec's `widget.rs:608-652`). The v0.1
//! P4.10 carrier shipped these arms WITHOUT any behavioral test —
//! audit-only signal-recompute tests covered expand/collapse via
//! `Tree::expand` / `Tree::collapse` directly, but the keyboard path
//! through `Widget::handle` was a `pub fn` with zero proof of
//! behavioral correctness. Per the P4.10-fix1 card § Sub-deliverable E
//! this file lands four mechanism-witness tests covering:
//!
//! 1. `ArrowDown` advances `selected_signal` to the next visible row.
//! 2. `ArrowUp` retreats `selected_signal` to the previous visible row.
//! 3. `ArrowRight` on a collapsed expandable row expands that row
//!    (inserts the id into `expanded_signal`).
//! 4. `ArrowLeft` on an expanded row collapses that row (removes the
//!    id from `expanded_signal`).
//!
//! Each test constructs a `Tree<MockModel>` over the canonical 10-node
//! fixture mirrored from `tree_expand_collapse.rs` (the same shape used
//! by the V-22 ship-gate), dispatches a single `UiEvent::KeyDown`
//! through `Widget::handle` with a freshly-built `EventCtx`, and
//! asserts on the post-dispatch signal state. The pattern mirrors
//! `crates/openapp-widgets/tests/sa23_keyboard_shortcuts.rs`'s
//! `dispatch<W: Widget>(widget, event)` helper.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::event::{EventResult, Key, Modifiers, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::Tree;

use common::on_main;

// ──────────────────────────────────────────────────────────────────────
// MockModel — deterministic 4-node fixture
// ──────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct MockNode {
    label: String,
    expandable: bool,
}
impl MockNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for MockNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// 4-node fixture: root + 2 children + 1 grandchild.
///
/// ```text
/// 0 Root         (expandable)
/// ├ 1 Child A    (leaf)
/// └ 2 Child B    (expandable)
///    └ 3 Grand   (leaf)
/// ```
struct MockModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<MockNode>,
}
impl MockModel {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                MockNode {
                    label: "Root".into(),
                    expandable: true,
                },
                MockNode {
                    label: "Child A".into(),
                    expandable: false,
                },
                MockNode {
                    label: "Child B".into(),
                    expandable: true,
                },
                MockNode {
                    label: "Grand".into(),
                    expandable: false,
                },
            ],
        }
    }
}
impl openapp_model::TreeNavigation for MockModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2],
            2 => vec![3],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for MockModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for MockModel {
    type Item = MockNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<MockNode> {
        let node: &MockNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &MockNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

/// Construct a fresh `EventCtx` + dispatch a single event through the
/// widget's `Widget::handle`. Mirrors `sa23_keyboard_shortcuts.rs`'s
/// helper. The repaint flag is dropped at the end of each call — we
/// assert on signal-side state mutations, not on repaint requests.
fn dispatch<W: Widget + ?Sized>(
    widget: &W,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// ──────────────────────────────────────────────────────────────────────
// Test 1 — ArrowDown advances to next visible row.
// ──────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree::Widget::handle KeyDown ArrowDown calls next_visible(current) then select(next) — selected_signal advances to next row in depth-first preorder of visible nodes
#[test]
fn p4_10_fix1_arrow_down_advances_selection_to_next_visible_row() {
    on_main(|| {
        let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
        // Expand the root so 3 rows are visible (Root + Child A + Child B).
        tree.expand(0);
        assert!(
            tree.selection_signal().peek().first().copied().is_none(),
            "pre: selected_signal is None"
        );

        // ArrowDown — should select the root (the next_visible(None)
        // returns the first visible row).
        let result = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "first ArrowDown from None must be Handled (next_visible(None) = root)"
        );
        assert_eq!(
            tree.selection_signal().peek().first().copied(),
            Some(0),
            "ArrowDown(1): selected_signal advances to Root"
        );

        // ArrowDown again — should advance to Child A (the first
        // child after root in depth-first preorder).
        let result = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "ArrowDown(2) from Root must be Handled"
        );
        assert_eq!(
            tree.selection_signal().peek().first().copied(),
            Some(1),
            "ArrowDown(2): selected_signal advances to Child A"
        );

        // ArrowDown again — advance to Child B.
        let _ = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            tree.selection_signal().peek().first().copied(),
            Some(2),
            "ArrowDown(3): selected_signal advances to Child B"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────
// Test 2 — ArrowUp retreats to previous visible row.
// ──────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree::Widget::handle KeyDown ArrowUp calls prev_visible(current) then select(prev) — selected_signal retreats to previous row in depth-first preorder of visible nodes
#[test]
fn p4_10_fix1_arrow_up_retreats_selection_to_prev_visible_row() {
    on_main(|| {
        let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
        // Expand root + pre-select Child B (the third visible row).
        tree.expand(0);
        tree.select(Some(2));
        assert_eq!(tree.selection_signal().peek().first().copied(), Some(2));

        // ArrowUp — retreat to Child A.
        let result = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "ArrowUp from Child B must be Handled"
        );
        assert_eq!(
            tree.selection_signal().peek().first().copied(),
            Some(1),
            "ArrowUp(1): selected_signal retreats to Child A"
        );

        // ArrowUp again — retreat to Root.
        let _ = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            tree.selection_signal().peek().first().copied(),
            Some(0),
            "ArrowUp(2): selected_signal retreats to Root"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────
// Test 3 — ArrowRight expands a collapsed expandable row.
// ──────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree::Widget::handle KeyDown ArrowRight on a collapsed expandable selection calls expand(id) — expanded_signal acquires the id
#[test]
fn p4_10_fix1_arrow_right_expands_collapsed_expandable_node() {
    on_main(|| {
        let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
        // Select the root WITHOUT expanding it.
        tree.select(Some(0));
        assert!(
            !tree.expanded_signal().peek().contains(&0),
            "pre: Root is collapsed"
        );

        // ArrowRight — should expand the selected (collapsed
        // expandable) row.
        let result = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowRight;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "ArrowRight on collapsed expandable Root must be Handled"
        );
        assert!(
            tree.expanded_signal().peek().contains(&0),
            "ArrowRight: expanded_signal now contains Root"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────
// Test 4 — ArrowLeft collapses an expanded row.
// ──────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L6; kind=mechanism-witness; mechanism=Tree::Widget::handle KeyDown ArrowLeft on an expanded selection calls collapse(id) — expanded_signal sheds the id
#[test]
fn p4_10_fix1_arrow_left_collapses_expanded_node() {
    on_main(|| {
        let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
        tree.expand(0);
        tree.select(Some(0));
        assert!(tree.expanded_signal().peek().contains(&0));

        // ArrowLeft — should collapse the selected expanded row.
        let result = dispatch(&tree, &{
            let __w606_input_0 = Key::ArrowLeft;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "ArrowLeft on expanded Root must be Handled"
        );
        assert!(
            !tree.expanded_signal().peek().contains(&0),
            "ArrowLeft: expanded_signal no longer contains Root"
        );
    });
}
