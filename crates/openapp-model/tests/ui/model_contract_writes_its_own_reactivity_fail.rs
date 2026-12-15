//! w6-13a — the divergent shape no longer compiles: a model contract's
//! implementor cannot write `reactivity()` / `subscribe()` itself (they are
//! PROVIDED from `ModelPublisher::notifier()` by the sealed `ModelChannels`), so
//! it cannot answer them from different publishers.
use openapp_model::{
    ListChange, ListModel, ModelPublisher, ModelReactivity, Notifier, Subscription,
    VecModel,
};

struct Divergent {
    own: ModelReactivity,
    deltas: VecModel<i32>,
}

impl ModelPublisher for Divergent {
    type Change = ListChange;
    fn notifier(&self) -> Notifier<ListChange> {
        self.deltas.notifier()
    }
}

impl ListModel for Divergent {
    type Item = i32;
    fn reactivity(&self) -> ModelReactivity {
        self.own.clone()
    }
    fn len_untracked(&self) -> usize {
        self.deltas.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.deltas.item_untracked(index)
    }
    fn subscribe(&self, listener: Box<dyn FnMut(&ListChange)>) -> Subscription {
        use openapp_model::ModelChannels;
        self.deltas.subscribe(listener)
    }
}

fn main() {}
