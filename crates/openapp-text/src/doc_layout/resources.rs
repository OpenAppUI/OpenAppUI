//! Common native resource synchronization, not a model revision.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RendererStamp {
    address: usize,
    key: (TypeId, u64),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ResourceContext {
    font_generation: u64,
    objects: Option<RendererStamp>,
    embeds: Option<RendererStamp>,
}
impl ResourceContext {
    // Exact retained provider binding only. Current metadata keys were already
    // observed by the preparing owner; no callback is permitted in this check.
    pub(super) fn object_binding_matches(&self, objects: Option<&dyn DocObjectRenderer>) -> bool {
        match (self.objects, objects) {
            (Some(stamp), Some(provider)) => {
                stamp.address == provider as *const dyn DocObjectRenderer as *const () as usize
            }
            (None, None) => true,
            _ => false,
        }
    }
    pub(super) fn reusable(&self) -> bool {
        self.font_generation != u64::MAX
            && self.objects.is_none_or(|stamp| stamp.key.1 != u64::MAX)
            && self.embeds.is_none_or(|stamp| stamp.key.1 != u64::MAX)
    }
    pub(super) fn new() -> Self {
        Self {
            font_generation: crate::font_install_generation(),
            objects: None,
            embeds: None,
        }
    }
}
impl DocLayoutIndex {
    /// Fingerprint of the native font/provider/base-style inputs already observed by the
    /// preparing owner. This pure read invokes no renderer or resource callback
    /// and does not synchronize or advance any preparation. `None` means an
    /// observed saturated resource explicitly refuses reusable output caching.
    /// Pair this value with the actual page's content and placement inputs;
    /// it is not a document revision or a standalone page-content version.
    pub fn prepared_resource_fingerprint(&self) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        if !self.resources.reusable() {
            return None;
        }
        let mut fingerprint = std::collections::hash_map::DefaultHasher::new();
        self.resources.hash(&mut fingerprint);
        // Same complete base input used by generation_changed in the native
        // layout owner. Rich paragraphs deliberately bypass the painter LRU;
        // their authored BlockId/version and these inputs still qualify reuse.
        let TextStyle {
            font_size,
            color,
            glyph_paint,
            font_family,
            weight,
            style,
            align,
            direction,
            decoration,
            letter_spacing,
            word_spacing,
            content_scale,
        } = self.base.as_ref()?;
        for value in [font_size, letter_spacing, word_spacing, content_scale] {
            value.to_bits().hash(&mut fingerprint);
        }
        color.to_rgba_u32().hash(&mut fingerprint);
        font_family.hash(&mut fingerprint);
        glyph_paint.hash(&mut fingerprint);
        weight.hash(&mut fingerprint);
        style.hash(&mut fingerprint);
        align.hash(&mut fingerprint);
        (*direction as u8).hash(&mut fingerprint);
        (*decoration as u8).hash(&mut fingerprint);
        Some(fingerprint.finish())
    }
    // Outer None means this entry point has no provider input; preserve it.
    // Some(None) explicitly selects the native no-renderer fallback.
    pub(super) fn sync_resources(
        &mut self,
        objects: Option<Option<&dyn DocObjectRenderer>>,
        embeds: Option<Option<&dyn DocEmbedRenderer>>,
    ) {
        let font = crate::font_install_generation();
        let object = objects.map(|provider| {
            provider.map(|provider| RendererStamp {
                address: provider as *const dyn DocObjectRenderer as *const () as usize,
                key: provider.layout_key(),
            })
        });
        let embed = embeds.map(|provider| {
            provider.map(|provider| RendererStamp {
                address: provider as *const dyn DocEmbedRenderer as *const () as usize,
                key: provider.layout_key(),
            })
        });
        let font_changed = self.resources.font_generation != font || font == u64::MAX;
        let objects_changed = object.is_some_and(|current| {
            current != self.resources.objects
                || current.is_some_and(|stamp| stamp.key.1 == u64::MAX)
        });
        let embeds_changed = embed.is_some_and(|current| {
            current != self.resources.embeds || current.is_some_and(|stamp| stamp.key.1 == u64::MAX)
        });
        self.resources.font_generation = font;
        if let Some(value) = object {
            self.resources.objects = value;
        }
        if let Some(value) = embed {
            self.resources.embeds = value;
        }
        if font_changed {
            self.engine = Rc::new(TextLayoutEngine::new());
            self.natural_ratio_cache.clear();
        }
        if font_changed || objects_changed {
            self.object_cache = ObjectMeasureCache::new();
        }
        if font_changed || objects_changed || embeds_changed {
            self.invalidate_region_resources();
            self.entries.clear();
            self.base = None;
            self.stacked_gap = f32::NAN;
        }
    }
}

/// Exact child keys belong to the existing native registry's derived cache.
/// HashMap resolves collisions with full TypeId equality; no aggregate hash is
/// substituted for the configuration values. Unchanged calls allocate nothing.
#[derive(Clone, Default)]
pub(super) struct EmbedKeys {
    typed: HashMap<TypeId, (TypeId, u64)>,
    fallback: Option<(TypeId, u64)>,
}
impl EmbedRendererRegistry {
    pub(super) fn resource_layout_key(&self) -> (TypeId, u64) {
        let fallback = self.fallback.as_deref().map(DocEmbedRenderer::layout_key);
        let mut no_reuse = fallback.is_some_and(|key| key.1 == u64::MAX);
        let header_changed = self.layout_keys.borrow().as_ref().is_none_or(|previous| {
            previous.typed.len() != self.typed.len() || previous.fallback != fallback
        });
        let mut changed =
            header_changed.then(|| self.layout_keys.borrow().clone().unwrap_or_default());
        for (&payload, provider) in &self.typed {
            // No registry cache borrow crosses an application key callback.
            let key = provider.layout_key();
            no_reuse |= key.1 == u64::MAX;
            let same = self
                .layout_keys
                .borrow()
                .as_ref()
                .is_some_and(|previous| previous.typed.get(&payload) == Some(&key));
            if !same && changed.is_none() {
                changed = Some(self.layout_keys.borrow().clone().unwrap_or_default());
            }
            if let Some(current) = &mut changed {
                current.typed.insert(payload, key);
            }
        }
        if let Some(mut current) = changed {
            current
                .typed
                .retain(|payload, _| self.typed.contains_key(payload));
            current.fallback = fallback;
            *self.layout_keys.borrow_mut() = Some(current);
            self.layout_generation
                .set(self.layout_generation.get().saturating_add(1));
        }
        (
            TypeId::of::<Self>(),
            if no_reuse {
                u64::MAX
            } else {
                self.layout_generation.get()
            },
        )
    }
}

// DRAFT ONLY, private native saturation witness after approved implementation.
#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Embed {
        height: f32,
        calls: Rc<Cell<usize>>,
    }
    impl DocEmbedRenderer for Embed {
        fn measure(&self, _: &dyn Any, _: f32) -> f32 {
            self.calls.set(self.calls.get() + 1);
            self.height
        }
        fn paint(
            &self,
            _: &dyn Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
        }
    }
    #[cfg(feature = "skia")]
    #[test]
    fn prepared_resource_fingerprint_tracks_the_complete_native_base_style() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "actual native base");
        let base = TextStyle::plain(18.0, openapp_paint::Color::rgb(20, 30, 40));
        let mut index = DocLayoutIndex::new();
        index.relayout(&model, &base, 400.0);
        assert!(
            index.entries()[0].shaped().unwrap().height() > 0.0,
            "actual native paragraph precondition"
        );
        let original = index.prepared_resource_fingerprint().unwrap();
        index.relayout(&model, &base, 400.0);
        assert_eq!(index.prepared_resource_fingerprint(), Some(original));
        let mut changed = base.clone();
        changed.color = openapp_paint::Color::rgb(60, 70, 80);
        index.relayout(&model, &changed, 400.0);
        assert_ne!(
            index.prepared_resource_fingerprint(),
            Some(original),
            "equal geometry with different native ink needs a different key"
        );
        let mut changed = base.clone();
        changed.letter_spacing = 1.0;
        index.relayout(&model, &changed, 400.0);
        assert_ne!(index.prepared_resource_fingerprint(), Some(original));
        let mut changed = base.clone();
        changed.content_scale = 1.25;
        index.relayout(&model, &changed, 400.0);
        assert_ne!(index.prepared_resource_fingerprint(), Some(original));
        index.relayout(&model, &base, 400.0);
        assert_eq!(
            index.prepared_resource_fingerprint(),
            Some(original),
            "no model-wide preparation epoch belongs in this input key"
        );
    }
    #[test]
    fn saturated_registry_configuration_never_reuses_stale_native_embed_geometry() {
        let mut model = RichDocModel::new();
        model.insert_text(crate::DocCaret::start(), "actual body");
        model.push_embed(Rc::new(7_u32));
        let revision = model.version();
        let mut registry = EmbedRendererRegistry::new();
        registry.layout_generation.set(u64::MAX);
        let calls = Rc::new(Cell::new(0));
        registry.set_fallback(Embed {
            height: 40.0,
            calls: calls.clone(),
        });
        let mut index = DocLayoutIndex::new();
        let base = TextStyle::plain(24.0, openapp_paint::Color::rgb(0, 0, 0));
        index.relayout_with_embeds(&model, &base, 600.0, registry.seam());
        assert!(
            index.entries()[0].shaped().unwrap().height() > 0.0,
            "actual native backend precondition"
        );
        assert_eq!(index.entries()[1].height, 40.0);
        assert_eq!(calls.get(), 1);
        registry.set_fallback(Embed {
            height: 100.0,
            calls: calls.clone(),
        });
        assert_eq!(registry.layout_generation.get(), u64::MAX);
        index.relayout_with_embeds(&model, &base, 600.0, registry.seam());
        assert_eq!(model.version(), revision);
        assert_eq!(index.entries()[1].height, 100.0);
        assert_eq!(calls.get(), 2);
    }
}
