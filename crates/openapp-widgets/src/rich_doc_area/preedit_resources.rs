//! Resource inputs in the existing single accepted preedit value/key.
use super::*;
use openapp_text::doc_layout::EmbedProviderBindings;
use std::{any::TypeId, collections::HashMap};

struct ObjectProviderInput {
    provider: Rc<dyn DocObjectRenderer>,
    key: (TypeId, u64),
}
impl PartialEq for ObjectProviderInput {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.provider, &other.provider) && self.key == other.key
    }
}
#[derive(PartialEq)]
pub(super) struct PreparedResourceInputs {
    pub(super) font_generation: u64,
    pub(super) fields: Option<openapp_text::PreparedDocFields>,
    objects: Option<ObjectProviderInput>,
    embeds: EmbedProviderBindings,
    embed_keys: HashMap<Option<TypeId>, (TypeId, u64)>,
}
impl PreparedResourceInputs {
    pub(super) fn objects(&self) -> Option<Rc<dyn DocObjectRenderer>> {
        self.objects
            .as_ref()
            .map(|input| Rc::clone(&input.provider))
    }
    /// Only the preparing owner uses this across its ordinary committed
    /// resync. Preserve exact providers/keys/font; accept the ACTUAL observed
    /// post-resync registry generation rather than predicting an increment.
    pub(super) fn same_preparation_resources(&self, other: &Self) -> bool {
        if self.font_generation != other.font_generation
            || self.fields != other.fields
            || self.objects != other.objects
            || self.embed_keys != other.embed_keys
        {
            return false;
        }
        let before: HashMap<_, _> = self.embeds.providers().collect();
        before.len() == other.embeds.providers().count()
            && other.embeds.providers().all(|(role, provider)| {
                before
                    .get(&role)
                    .is_some_and(|old| Rc::ptr_eq(old, provider))
            })
    }
    /// Pure operands of the SAME existing geometry producer. Bindings were
    /// observed by this preparing owner; no metadata callback or sync occurs.
    pub(super) fn geometry_inputs(
        &self,
        registry: &EmbedRendererRegistry,
    ) -> Option<PreparedGeometryResources> {
        if !registry.has_same_provider_bindings(&self.embeds) {
            return None;
        }
        let object_layout = self.objects.as_ref().map(|input| {
            (
                input.provider.as_ref() as *const dyn DocObjectRenderer as *const () as usize,
                input.key.0,
                input.key.1,
            )
        });
        let embed_layout = (self.embeds.providers().next().is_some()).then(|| {
            (
                registry as *const EmbedRendererRegistry as usize,
                TypeId::of::<EmbedRendererRegistry>(),
                if self.embed_keys.values().any(|key| key.1 == u64::MAX) {
                    u64::MAX
                } else {
                    self.embeds.generation()
                },
            )
        });
        Some(PreparedGeometryResources {
            font_generation: self.font_generation,
            object_layout,
            embed_layout,
        })
    }
    pub(super) fn geometry_resources_match(
        &self,
        geometry: PreparedGeometryResources,
        registry: &EmbedRendererRegistry,
    ) -> bool {
        self.geometry_inputs(registry) == Some(geometry)
    }
    pub(super) fn reusable(&self) -> bool {
        self.font_generation != u64::MAX
            && self.embeds.generation() != u64::MAX
            && self
                .objects
                .as_ref()
                .is_none_or(|input| input.key.1 != u64::MAX)
            && self.embed_keys.values().all(|key| key.1 != u64::MAX)
    }
}
fn same_object(
    a: &Option<Rc<dyn DocObjectRenderer>>,
    b: &Option<Rc<dyn DocObjectRenderer>>,
) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}
impl RichDocAreaHandle {
    /// Page-only readers preserve their continuous fast-return behavior.
    pub(super) fn with_page_query<T>(
        &self,
        read: impl FnOnce(DocQueryCore<'_>) -> Option<T>,
    ) -> Option<T> {
        if !self.presentation.get().is_paged() {
            return read(self.query_core());
        }
        self.with_geometry_query(read)
    }
    /// Every view reads the SAME accepted current owner. The transform is a
    /// lexical input, never another cache/epoch/producer. Actual producers
    /// retain ordinary synchronization, including fresh MAX preparation.
    pub(super) fn with_geometry_query<T>(
        &self,
        read: impl FnOnce(DocQueryCore<'_>) -> Option<T>,
    ) -> Option<T> {
        let wrap = self
            .layout_bounds
            .get()
            .map_or(1.0, |bounds| self.preedit_wrap_width(bounds.size.width));
        self.with_preedit_publication(
            wrap,
            |publication| {
                let mut core = self.query_core();
                match publication {
                    super::preedit_cache::PreeditPublication::Committed => {}
                    super::preedit_cache::PreeditPublication::Unavailable => return None,
                    super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                        let bounds = self.layout_bounds.get()?;
                        core.accepted_query_view =
                            Some(core.view_tx_for_preedit(bounds, &prepared)?);
                    }
                }
                read(core)
            },
            |value| *value = None,
        )
    }
    /// Callback-free binding capture precedes metadata observations. Original
    /// provider Rcs stay retained, so matching cannot mistake allocator ABA.
    /// The two bounded sweeps detect observable configuration changes and are
    /// NOT an arbitrary external-resource atomic transaction or a retry loop.
    pub(super) fn capture_preedit_resources(&self) -> Option<Rc<PreparedResourceInputs>> {
        let objects = self.object_renderer.borrow().clone();
        let embeds = self.embeds.borrow().provider_bindings();
        let font_generation = openapp_text::font_install_generation();
        let fields = {
            let index = self.index.try_borrow().ok()?;
            if index.field_preparation_error().is_some() {
                return None;
            }
            index.prepared_fields()
        };
        // No model/index/page/cache/provider-cell/registry RefCell borrow spans
        // ANY application metadata callback below.
        let object_key = objects.as_ref().map(|provider| provider.layout_key());
        let providers: Vec<_> = embeds.providers().collect();
        let first: HashMap<_, _> = providers
            .iter()
            .map(|(role, provider)| (*role, provider.layout_key()))
            .collect();
        let second: HashMap<_, _> = providers
            .iter()
            .rev()
            .map(|(role, provider)| (*role, provider.layout_key()))
            .collect();
        drop(providers);
        let object_check = objects.as_ref().map(|provider| provider.layout_key());
        if first != second || object_key != object_check {
            return None;
        }
        if openapp_text::font_install_generation() != font_generation
            || !same_object(&objects, &self.object_renderer.borrow().clone())
            || !self.embeds.borrow().has_same_provider_bindings(&embeds)
            || {
                let index = self.index.try_borrow().ok()?;
                index.field_preparation_error().is_some() || index.prepared_fields() != fields
            }
        {
            return None;
        }
        let objects = objects
            .zip(object_key)
            .map(|(provider, key)| ObjectProviderInput { provider, key });
        Some(Rc::new(PreparedResourceInputs {
            font_generation,
            fields,
            objects,
            embeds,
            embed_keys: second,
        }))
    }
}

/// Existing paged-geometry key operands observed by the actual preparing owner.
/// Stored inside the SAME accepted value; no geometry/native owner or clock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PreparedGeometryResources {
    pub(super) font_generation: u64,
    pub(super) object_layout: Option<(usize, TypeId, u64)>,
    pub(super) embed_layout: Option<(usize, TypeId, u64)>,
}
impl DocQueryCore<'_> {
    /// Pure consumers and every sibling in a compound publication use this
    /// passed accepted value; they never reacquire Admission or ordinary-sync.
    pub(super) fn view_tx_for_preedit(
        &self,
        bounds: Rect<Committed>,
        prepared: &super::preedit_cache::PreparedPreeditParagraph,
    ) -> Option<DocViewTransform> {
        let region_projection = if self.presentation.get().is_paged() {
            match &prepared.scope {
                super::preedit_cache::PreparedPreeditScope::Region(scope) => {
                    let pages = self.page_layout.borrow();
                    let page = pages.pages().get(scope.occurrence.page)?;
                    Some(scope.geometry_input_for_page(page, &prepared.shaped)?)
                }
                _ => None,
            }
        } else {
            None
        };
        prepared.project_body_view(self.view_tx_for_resources(
            bounds,
            &prepared.resources,
            prepared.geometry_resources,
            region_projection,
        )?)
    }
    /// Preparing and consuming paths delegate to this SAME common pure owner.
    /// It consumes observed inputs; never ordinary-syncs a replacement plan.
    pub(super) fn view_tx_for_resources(
        &self,
        bounds: Rect<Committed>,
        inputs: &PreparedResourceInputs,
        geometry_resources: Option<PreparedGeometryResources>,
        region_projection: Option<super::region_geometry::CurrentRegionGeometryInput>,
    ) -> Option<DocViewTransform> {
        match self.presentation.get() {
            Presentation::Paged { page_gap, .. } => {
                let resources = geometry_resources?;
                if !inputs.geometry_resources_match(resources, &self.embeds.borrow()) {
                    return None;
                }
                let geometry = self.build_paged_geometry_for_inputs(
                    bounds,
                    page_gap,
                    resources,
                    true,
                    region_projection,
                );
                let occurrence = self.current_table_presentation(&geometry);
                Some(DocViewTransform::Paged(PagedView {
                    geometry,
                    occurrence,
                }))
            }
            Presentation::Continuous { .. } => {
                Some(DocViewTransform::new(bounds, self.scroll_offset_y()))
            }
        }
    }
}

impl RichDocArea {
    /// Internal pointer/geometry readers consume the admitted value. Actual
    /// layout/input producers retain their explicit ordinary preparation door.
    pub(super) fn current_query_view(&self, bounds: Rect<Committed>) -> Option<DocViewTransform> {
        match self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width))
        {
            super::preedit_cache::PreeditPublication::Unavailable => None,
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                self.query_core().view_tx_for_preedit(bounds, &prepared)
            }
            super::preedit_cache::PreeditPublication::Committed => Some(self.view_tx(bounds)),
        }
    }
}
