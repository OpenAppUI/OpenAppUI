//! Immutable provider bindings from the existing native registry owner.
use super::*;

/// Callback-free capture of original registry generation and provider bindings.
/// Retained provider Rcs preserve exact allocation identity while an accepted
/// native preparation is live. This value owns no document/payload or clock.
#[derive(Clone)]
pub struct EmbedProviderBindings {
    generation: u64,
    typed: HashMap<TypeId, Rc<dyn DocEmbedRenderer>>,
    fallback: Option<Rc<dyn DocEmbedRenderer>>,
}
fn same_provider(
    a: &Option<Rc<dyn DocEmbedRenderer>>,
    b: &Option<Rc<dyn DocEmbedRenderer>>,
) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}
impl PartialEq for EmbedProviderBindings {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.typed.len() == other.typed.len()
            && self.typed.iter().all(|(kind, provider)| {
                other
                    .typed
                    .get(kind)
                    .is_some_and(|other| Rc::ptr_eq(provider, other))
            })
            && same_provider(&self.fallback, &other.fallback)
    }
}
impl Eq for EmbedProviderBindings {}
impl EmbedProviderBindings {
    /// The original registry's numeric generation at capture, including MAX.
    pub fn generation(&self) -> u64 {
        self.generation
    }
    /// Original typed PAYLOAD bindings and the separately identified fallback.
    /// Iteration invokes no application callback; order carries no identity.
    /// Call layout_key only AFTER releasing the registry's enclosing borrow.
    pub fn providers(&self) -> impl Iterator<Item = (Option<TypeId>, &Rc<dyn DocEmbedRenderer>)> {
        self.typed
            .iter()
            .map(|(kind, provider)| (Some(*kind), provider))
            .chain(self.fallback.iter().map(|provider| (None, provider)))
    }
}
impl EmbedRendererRegistry {
    /// Capture exact immutable bindings without layout_key/measure/paint/describe.
    /// The registry's existing derived layout_keys and generation remain owned
    /// here; no clone aggregate or replacement cache/clock is introduced.
    pub fn provider_bindings(&self) -> EmbedProviderBindings {
        EmbedProviderBindings {
            generation: self.layout_generation.get(),
            typed: self.typed.clone(),
            fallback: self.fallback.clone(),
        }
    }
    /// Recheck the original generation and exact role/type/Rc associations.
    /// No application callback or allocation occurs at this boundary.
    pub fn has_same_provider_bindings(&self, accepted: &EmbedProviderBindings) -> bool {
        self.layout_generation.get() == accepted.generation
            && self.typed.len() == accepted.typed.len()
            && self.typed.iter().all(|(kind, provider)| {
                accepted
                    .typed
                    .get(kind)
                    .is_some_and(|old| Rc::ptr_eq(provider, old))
            })
            && same_provider(&self.fallback, &accepted.fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Provider {
        key: Rc<Cell<u64>>,
        calls: Rc<Cell<usize>>,
    }
    impl DocEmbedRenderer for Provider {
        fn layout_key(&self) -> (TypeId, u64) {
            self.calls.set(self.calls.get() + 1);
            (TypeId::of::<Self>(), self.key.get())
        }
        fn measure(&self, _: &dyn Any, _: f32) -> f32 {
            panic!("binding capture cannot measure")
        }
        fn paint(
            &self,
            _: &dyn Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
            panic!("binding capture cannot paint")
        }
    }
    impl<P: 'static> TypedDocEmbedRenderer<P> for Provider {
        fn layout_key(&self) -> (TypeId, u64) {
            DocEmbedRenderer::layout_key(self)
        }
        fn measure(&self, _: &P, _: f32) -> f32 {
            panic!("binding capture cannot measure typed payload")
        }
        fn paint(
            &self,
            _: &P,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
            panic!("binding capture cannot paint typed payload")
        }
    }
    #[test]
    fn binding_capture_match_and_set_equality_invoke_zero_callbacks() {
        let calls = Rc::new(Cell::new(0));
        let mut registry = EmbedRendererRegistry::new();
        registry.set_fallback(Provider {
            key: Rc::new(Cell::new(0)),
            calls: calls.clone(),
        });
        registry.insert::<u32>(Provider {
            key: Rc::new(Cell::new(0)),
            calls: calls.clone(),
        });
        registry.insert::<u64>(Provider {
            key: Rc::new(Cell::new(0)),
            calls: calls.clone(),
        });
        let snapshot = registry.provider_bindings();
        assert_eq!(snapshot.providers().count(), 3);
        let roles: std::collections::HashSet<_> =
            snapshot.providers().map(|(role, _)| role).collect();
        assert_eq!(
            roles,
            [None, Some(TypeId::of::<u32>()), Some(TypeId::of::<u64>())]
                .into_iter()
                .collect()
        );
        let mut reordered = snapshot.clone();
        let mut reversed: Vec<_> = snapshot.typed.iter().collect();
        reversed.reverse();
        reordered.typed = reversed
            .into_iter()
            .map(|(kind, provider)| (*kind, Rc::clone(provider)))
            .collect();
        assert!(
            snapshot == reordered,
            "typed binding equality is independent of enumeration order"
        );
        assert!(registry.has_same_provider_bindings(&snapshot));
        assert!(snapshot == snapshot.clone());
        assert_eq!(calls.get(), 0, "snapshot/matcher/Eq are callback-free");
        let empty = EmbedRendererRegistry::new();
        assert_eq!(empty.provider_bindings().providers().count(), 0);
        assert!(!empty.has_same_provider_bindings(&snapshot));
    }
    #[test]
    fn max_generation_and_equal_reported_key_do_not_hide_provider_replacement_or_retirement() {
        let calls = Rc::new(Cell::new(0));
        let key = Rc::new(Cell::new(0));
        let mut registry = EmbedRendererRegistry::new();
        registry.layout_generation.set(u64::MAX);
        registry.set_fallback(Provider {
            key: key.clone(),
            calls: calls.clone(),
        });
        let snapshot = registry.provider_bindings();
        assert_eq!(snapshot.generation(), u64::MAX);
        let old = Rc::downgrade(snapshot.providers().next().unwrap().1);
        registry.set_fallback(Provider {
            key,
            calls: calls.clone(),
        });
        assert!(!registry.has_same_provider_bindings(&snapshot));
        assert!(old.upgrade().is_some());
        assert_eq!(calls.get(), 0);
        drop(snapshot);
        assert!(old.upgrade().is_none());
    }
    #[test]
    fn exact_child_keys_distinguish_successive_configuration_changes_hidden_by_fresh_clone_aggregate(
    ) {
        let calls = Rc::new(Cell::new(0));
        let key = Rc::new(Cell::new(0));
        let mut registry = EmbedRendererRegistry::new();
        registry.set_fallback(Provider {
            key: key.clone(),
            calls,
        });
        let _ = registry.layout_key();
        let snapshot = registry.provider_bindings();
        key.set(1);
        let clone_b = registry.clone().layout_key();
        let actual_b = snapshot.providers().next().unwrap().1.layout_key();
        key.set(2);
        let clone_c = registry.clone().layout_key();
        let actual_c = snapshot.providers().next().unwrap().1.layout_key();
        assert_eq!(
            clone_b, clone_c,
            "fresh cloned aggregate generations collide"
        );
        assert_ne!(
            actual_b, actual_c,
            "exact source provider configurations remain distinct"
        );
        assert!(
            registry.has_same_provider_bindings(&snapshot),
            "binding equality alone cannot establish external configuration currentness"
        );
    }
}
