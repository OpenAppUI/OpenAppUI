//! Borrowed accessibility dispatch bindings. Publication reads these same entries;
//! role conversion describes semantics and never manufactures an action handler.
use crate::EventCtx;
use openapp_a11y::{AxExpandAction, AxTextPosition, AxValueAction};
use std::rc::Rc;

/// Which published surface of a widget receives the action. A real node receives
/// its widget bindings; a synthetic collection item carries its stable model key
/// so publication and delivery select the same ephemeral action table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxActionTarget {
    /// The real widget node (including its editable-text selection contract).
    Node,
    /// One synthetic collection item, identified by its stable model key.
    Item(u64),
    /// Existing primary text beneath an explicit compound container.
    PrimaryText,
    /// One keyed original text source, independent of visual copies.
    TextSurface(u64),
    /// One semantic original inline text item, keyed by its producer.
    InlineText(u64),
}

/// A validated request after the wire protocol and text-run owner maps resolve.
#[derive(Clone, Copy, Debug)]
pub(crate) enum AxActionDispatch {
    Click,
    Focus,
    Reveal,
    Value(AxValueAction),
    Expand(AxExpandAction),
    Selection {
        anchor: AxTextPosition,
        focus: AxTextPosition,
    },
}
impl AxActionDispatch {
    pub(crate) fn action(self) -> crate::AxAction {
        match self {
            Self::Click => crate::AxAction::Click,
            Self::Focus => crate::AxAction::Focus,
            Self::Reveal => crate::AxAction::ScrollIntoView,
            Self::Value(AxValueAction::Increment) => crate::AxAction::Increment,
            Self::Value(AxValueAction::Decrement) => crate::AxAction::Decrement,
            Self::Value(AxValueAction::SetValue(_)) => crate::AxAction::SetValue,
            Self::Expand(AxExpandAction::Expand) => crate::AxAction::Expand,
            Self::Expand(AxExpandAction::Collapse) => crate::AxAction::Collapse,
            Self::Selection { .. } => crate::AxAction::SetTextSelection,
        }
    }
}
#[derive(Clone, Copy)]
enum Plain {
    Click,
    Focus,
    Reveal,
}
#[derive(Clone, Copy)]
enum Value {
    Increment,
    Decrement,
    Set,
}
type ContextBinding<'a> = Box<dyn Fn(&mut EventCtx<'_>) + 'a>;
type ValueBinding<'a> = Rc<dyn Fn(AxValueAction, &mut EventCtx<'_>) + 'a>;
type ExpansionBinding<'a> = Box<dyn Fn(AxExpandAction, &mut EventCtx<'_>) + 'a>;
type SelectionBinding<'a> = Box<dyn Fn(AxTextPosition, AxTextPosition, &mut EventCtx<'_>) + 'a>;
enum Binding<'a> {
    Plain(Plain, ContextBinding<'a>),
    Value(Value, ValueBinding<'a>),
    Expand(AxExpandAction, ExpansionBinding<'a>),
    Selection(SelectionBinding<'a>),
}
impl Binding<'_> {
    fn action(&self) -> crate::AxAction {
        match self {
            Self::Plain(Plain::Click, _) => crate::AxAction::Click,
            Self::Plain(Plain::Focus, _) => crate::AxAction::Focus,
            Self::Plain(Plain::Reveal, _) => crate::AxAction::ScrollIntoView,
            Self::Value(Value::Increment, _) => crate::AxAction::Increment,
            Self::Value(Value::Decrement, _) => crate::AxAction::Decrement,
            Self::Value(Value::Set, _) => crate::AxAction::SetValue,
            Self::Expand(AxExpandAction::Expand, _) => crate::AxAction::Expand,
            Self::Expand(AxExpandAction::Collapse, _) => crate::AxAction::Collapse,
            Self::Selection(_) => crate::AxAction::SetTextSelection,
        }
    }
    fn invoke(&self, request: AxActionDispatch, ctx: &mut EventCtx<'_>) {
        match (self, request) {
            (
                Self::Plain(_, apply),
                AxActionDispatch::Click | AxActionDispatch::Focus | AxActionDispatch::Reveal,
            ) => apply(ctx),
            (Self::Value(_, apply), AxActionDispatch::Value(action)) => apply(action, ctx),
            (Self::Expand(_, apply), AxActionDispatch::Expand(action)) => apply(action, ctx),
            (Self::Selection(apply), AxActionDispatch::Selection { anchor, focus }) => {
                apply(anchor, focus, ctx)
            }
            _ => unreachable!("action identity selects its typed payload"),
        }
    }
}

/// An immutable publication snapshot, obtainable only from a bound table.
/// Empty metadata is honest; non-empty metadata requires the corresponding bindings.
#[derive(Default)]
pub struct AxActionDeclarations(Vec<crate::AxAction>);
impl AxActionDeclarations {
    pub(crate) fn without_text_selection(mut self) -> Self {
        self.0
            .retain(|action| *action != crate::AxAction::SetTextSelection);
        self
    }
    pub(crate) fn apply_to(&self, node: &mut accesskit::Node) {
        for action in &self.0 {
            node.add_action(action.to_accesskit());
        }
    }
}

/// A widget's ephemeral declared-and-handled accessibility contract.
///
/// This is a dispatch binding for Widget implementors, not an app callback
/// builder. Every entry requires its binding; the action is derived from that
/// entry's typed variant. The table borrows the producer and is never retained
/// by the runtime or publisher. Disabled filtering is shared by both readers.
#[derive(Default)]
pub struct AxActionTable<'a> {
    entries: Vec<Binding<'a>>,
}
impl<'a> AxActionTable<'a> {
    fn push(&mut self, binding: Binding<'a>) {
        let action = binding.action();
        assert!(
            !self.entries.iter().any(|entry| entry.action() == action),
            "duplicate accessibility binding: {action:?}"
        );
        self.entries.push(binding);
    }
    /// Bind activation to the widget's ordinary activation implementation.
    pub fn click(mut self, apply: impl Fn(&mut EventCtx<'_>) + 'a) -> Self {
        self.push(Binding::Plain(Plain::Click, Box::new(apply)));
        self
    }
    /// Bind activation of a text-entry surface to focus of its live recipient.
    /// The private AX dispatcher always establishes this recipient before invoking
    /// the table. The binding uses the same normal focus request as Focus, with no
    /// pointer synthesis or geometry-dependent hit test.
    pub fn click_to_focus(self) -> Self {
        self.click(|ctx| {
            let id = ctx
                .recipient_id
                .expect("AX activation binding requires its live recipient");
            ctx.request_focus(crate::WidgetHandle::<dyn crate::Widget>::from_id(id));
        })
    }
    /// Bind focus to the framework's normal focus request path.
    pub fn focus(mut self, apply: impl Fn(&mut EventCtx<'_>) + 'a) -> Self {
        self.push(Binding::Plain(Plain::Focus, Box::new(apply)));
        self
    }
    /// Bind reveal without activation; this entry survives disabled filtering.
    pub fn reveal(mut self, apply: impl Fn(&mut EventCtx<'_>) + 'a) -> Self {
        self.push(Binding::Plain(Plain::Reveal, Box::new(apply)));
        self
    }
    /// Bind the three numeric operations to one exhaustive value implementation.
    pub fn values(mut self, apply: impl Fn(AxValueAction, &mut EventCtx<'_>) + 'a) -> Self {
        let apply: ValueBinding<'a> = Rc::new(apply);
        for direction in [Value::Increment, Value::Decrement, Value::Set] {
            self.push(Binding::Value(direction, Rc::clone(&apply)));
        }
        self
    }
    /// Bind only the direction that changes the current expanded state.
    pub fn expansion(
        mut self,
        expanded: bool,
        apply: impl Fn(AxExpandAction, &mut EventCtx<'_>) + 'a,
    ) -> Self {
        self.push(Binding::Expand(
            if expanded {
                AxExpandAction::Collapse
            } else {
                AxExpandAction::Expand
            },
            Box::new(apply),
        ));
        self
    }
    /// Bind selection endpoints already resolved through the text-run owner map.
    pub fn text_selection(
        mut self,
        apply: impl Fn(AxTextPosition, AxTextPosition, &mut EventCtx<'_>) + 'a,
    ) -> Self {
        self.push(Binding::Selection(Box::new(apply)));
        self
    }
    /// The published vocabulary, derived from the dispatch entries themselves.
    pub fn actions(&self) -> impl Iterator<Item = crate::AxAction> + '_ {
        self.entries.iter().map(Binding::action)
    }
    /// Snapshot the exact vocabulary bound by this table for publication.
    pub fn declarations(&self) -> AxActionDeclarations {
        AxActionDeclarations(self.actions().collect())
    }
    pub(crate) fn supports(&self, action: crate::AxAction) -> bool {
        self.actions().any(|declared| declared == action)
    }
    pub(crate) fn filtered(mut self, disabled: bool) -> Self {
        if disabled {
            self.entries
                .retain(|entry| matches!(entry, Binding::Plain(Plain::Reveal, _)));
        }
        self
    }
    pub(crate) fn dispatch(&self, request: AxActionDispatch, ctx: &mut EventCtx<'_>) -> bool {
        let Some(binding) = self
            .entries
            .iter()
            .find(|binding| binding.action() == request.action())
        else {
            return false;
        };
        binding.invoke(request, ctx);
        true
    }
}

/// One factory used by publication and dispatch. The runtime focus authority
/// contributes its actual binding; roles contribute no handlers.
pub(crate) fn for_widget<'a>(
    arena: &'a crate::WidgetArena,
    id: openapp_geo::WidgetId,
    target: AxActionTarget,
    disabled: bool,
) -> AxActionTable<'a> {
    if arena.in_dropping_subtree(id) || arena.is_ax_suppressed(id) {
        return AxActionTable::default();
    }
    let Some(widget) = arena.get(id) else {
        return AxActionTable::default();
    };
    let mut table = widget.accessibility_actions(target);
    if target == AxActionTarget::Node
        && widget.is_focusable()
        && !table.supports(crate::AxAction::Focus)
    {
        table = table.focus(move |ctx| {
            ctx.request_focus(crate::WidgetHandle::<dyn crate::Widget>::from_id(id))
        });
    }
    table.filtered(disabled || arena.pseudo_state_bits(id) & crate::pseudo::DISABLED != 0)
}
