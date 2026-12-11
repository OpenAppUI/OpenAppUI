//! Closed root-story publication over the same native story source evaluator.
use super::*;
use crate::{DocSectionStorySource, PageSetup};

/// One root slot's retained content choice; file-format linking policy remains
/// application-owned. A default slot cannot inherit a nonexistent parent.
#[derive(Clone, Copy, Debug)]
pub enum DocRootStoryChoice {
    /// Inherit the existing default/parity selector (variant slots only).
    Inherit,
    /// Explicitly suppress content, retaining blank intent for variants.
    Blank,
    /// Bind this plan-local source with its validated placement.
    Source(usize, PageRegionSettings),
}
/// One unique root role/class target in an atomic native story plan. Bindings refer to plan-local source indices and are validated together before publishing changes to the document.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DocRootStoryBinding {
    /// Header or footer role.
    pub role: PageRegionRole,
    /// None selects the root default; Some selects a physical class.
    pub variant: Option<PageRegionVariant>,
    /// Original-source choice or explicit blank/inheritance intent.
    pub choice: DocRootStoryChoice,
}
impl DocRootStoryBinding {
    /// Declare one exact root slot without allocating any source identity.
    pub fn new(
        role: PageRegionRole,
        variant: Option<PageRegionVariant>,
        choice: DocRootStoryChoice,
    ) -> Self {
        Self {
            role,
            variant,
            choice,
        }
    }
}
/// How an editor handles explicit deletion of its active original region. Returning to the body requires explicit intent; refusal leaves the original source and editor selection intact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocStoryRetirement {
    /// Refuse the whole plan while its active original story would disappear.
    #[default]
    RefuseActive,
    /// For explicit source deletion, return through the native parked body
    /// selection in the same history step. Unbinding an active retained source
    /// still refuses; choose its next editing destination explicitly first.
    ReturnToBody,
}
/// Atomic root originals, bindings, activation, optional paper intent and
/// explicit source retirement. No application callback executes in this plan.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct DocRootStoryPlan {
    /// Every source instruction must be used by at least one binding.
    pub sources: Vec<DocSectionStorySource>,
    /// Unique role/class targets, evaluated against the existing native graph.
    pub bindings: Vec<DocRootStoryBinding>,
    /// Optional class activation; None retains the current source intent.
    pub activation: Option<PageRegionActivation>,
    /// Optional native paper/body-edge intent in this same atomic publication.
    pub page_setup: Option<PageSetup>,
    /// Scoped originals to retire, including all their native role bindings.
    pub removals: Vec<DocRegionSource>,
    /// Editor-only active-story retirement policy.
    pub retirement: DocStoryRetirement,
}
impl DocRootStoryPlan {
    /// Build the complete source/binding payload, retaining other intent and
    /// refusing active-story retirement unless explicitly requested.
    pub fn new(sources: Vec<DocSectionStorySource>, bindings: Vec<DocRootStoryBinding>) -> Self {
        Self {
            sources,
            bindings,
            ..Self::default()
        }
    }
}
/// A closed root plan was refused before any source or input publication. Invalid aliases, bindings and active-source retirement cannot leave a partially applied story graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocStoryPlanError {
    /// A source is foreign, missing, duplicated, unused or also retired.
    InvalidSource,
    /// A target is duplicated or a default slot attempts inheritance.
    InvalidBinding,
    /// Native placement or page setup is invalid.
    InvalidSettings,
    /// The plan would retire or unbind the currently edited original story.
    ActiveStory,
    /// Provisional input or an active gesture must finish first.
    InputBusy,
}
impl fmt::Display for DocStoryPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSource => "invalid root story source",
            Self::InvalidBinding => "invalid root story binding",
            Self::InvalidSettings => "invalid root story placement",
            Self::ActiveStory => "root plan would retire the active story",
            Self::InputBusy => "native input is busy",
        })
    }
}
impl std::error::Error for DocStoryPlanError {}
impl RichDocModel {
    /// Publish a validated root plan atomically using the same source creation,
    /// style adoption and target remapping as section-story plans. Invalid plans
    /// change neither the live model nor its allocation high-water marks.
    pub fn author_root_stories(
        &mut self,
        plan: DocRootStoryPlan,
    ) -> Result<Vec<DocRegionSource>, DocStoryPlanError> {
        use DocStoryPlanError::{InvalidBinding, InvalidSettings, InvalidSource};
        for source in &plan.sources {
            if let DocSectionStorySource::Clone(source) | DocSectionStorySource::Existing(source) =
                source
                && (!self.owns_region_source(source) || plan.removals.contains(source))
            {
                return Err(InvalidSource);
            }
        }
        for (i, source) in plan.removals.iter().enumerate() {
            if !self.owns_region_source(source) || plan.removals[..i].contains(source) {
                return Err(InvalidSource);
            }
        }
        for (i, binding) in plan.bindings.iter().enumerate() {
            if plan.bindings[..i]
                .iter()
                .any(|b| b.role == binding.role && b.variant == binding.variant)
            {
                return Err(InvalidBinding);
            }
            match binding.choice {
                DocRootStoryChoice::Inherit if binding.variant.is_none() => {
                    return Err(InvalidBinding)
                }
                DocRootStoryChoice::Source(index, settings) => {
                    if index >= plan.sources.len() {
                        return Err(InvalidSource);
                    }
                    if !settings.valid() {
                        return Err(InvalidSettings);
                    }
                }
                _ => {}
            }
        }
        if (0..plan.sources.len()).any(|i| {
            !plan
                .bindings
                .iter()
                .any(|b| matches!(b.choice,DocRootStoryChoice::Source(j,_)if j==i))
        }) {
            return Err(InvalidSource);
        }
        if plan
            .page_setup
            .as_ref()
            .is_some_and(|s| s.clone().normalized().as_ref() != Some(s))
        {
            return Err(InvalidSettings);
        }
        let mut draft = self.clone();
        let sources = draft
            .author_story_sources(plan.sources)
            .map_err(|_| InvalidSource)?;
        for binding in plan.bindings {
            let choice = match binding.choice {
                DocRootStoryChoice::Inherit => PageRegionOverride::Inherit,
                DocRootStoryChoice::Blank => PageRegionOverride::Blank,
                DocRootStoryChoice::Source(index, settings) => PageRegionOverride::Bound(
                    PageRegionBinding::new(sources[index].id()).with_settings(settings),
                ),
            };
            if let Some(variant) = binding.variant {
                draft
                    .set_page_region_override(variant, binding.role, choice)
                    .map_err(|_| InvalidSettings)?;
            } else {
                let source = match choice {
                    PageRegionOverride::Bound(value) => Some(value),
                    _ => None,
                };
                draft
                    .set_page_region(binding.role, source)
                    .map_err(|_| InvalidSettings)?;
            }
        }
        if let Some(value) = plan.activation {
            draft.set_page_region_activation(value);
        }
        if let Some(value) = plan.page_setup {
            let _ = draft.set_page_setup(value);
        }
        for source in plan.removals {
            if !draft.remove_region(source.id()) {
                return Err(InvalidSource);
            }
        }
        *self = draft;
        Ok(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn binding(index: usize, variant: Option<PageRegionVariant>) -> DocRootStoryBinding {
        DocRootStoryBinding::new(
            PageRegionRole::Header,
            variant,
            DocRootStoryChoice::Source(index, PageRegionSettings::default()),
        )
    }
    #[test]
    fn g258_root_and_section_sources_share_clone_identity_and_dormant_binding_rules() {
        let mut m = RichDocModel::new();
        let id = m
            .create_region(vec![RegionParagraphContent::default().with_text(
                StyledString::with_text("original rich story", crate::RichStyle::plain()),
            )])
            .unwrap();
        let original = m.region_source(id).unwrap();
        let mut plan = DocRootStoryPlan::new(
            vec![
                DocSectionStorySource::Existing(original.clone()),
                DocSectionStorySource::Clone(original.clone()),
                DocSectionStorySource::Blank,
            ],
            vec![
                binding(0, None),
                binding(1, Some(PageRegionVariant::First)),
                binding(2, Some(PageRegionVariant::Even)),
            ],
        );
        plan.activation = Some(PageRegionActivation {
            first: Some(false),
            even: Some(false),
        });
        plan.page_setup = Some(PageSetup::default().with_body_boundaries(
            crate::PageBodyBoundary::Fixed,
            crate::PageBodyBoundary::Expand,
        ));
        let sources = m.author_root_stories(plan).unwrap();
        assert_eq!(sources[0], original);
        assert_ne!(sources[1], sources[0]);
        assert_ne!(sources[2], sources[0]);
        assert_eq!(
            m.region(sources[1].id()).unwrap().paragraphs()[0]
                .text()
                .as_str(),
            "original rich story"
        );
        assert_ne!(
            m.region(id).unwrap().paragraphs()[0].id(),
            m.region(sources[1].id()).unwrap().paragraphs()[0].id()
        );
        assert_eq!(m.page_region_activation().first, Some(false));
        assert_eq!(
            m.page_setup().header_body_boundary,
            crate::PageBodyBoundary::Fixed
        );
        let snapshot = m.clone();
        let version = m.version();
        let quiet = DocRootStoryPlan::new(
            vec![DocSectionStorySource::Existing(original.clone())],
            vec![binding(0, None)],
        );
        m.author_root_stories(quiet).unwrap();
        assert_eq!(m.version(), version);
        let retire = DocRootStoryPlan {
            removals: vec![original],
            ..Default::default()
        };
        m.author_root_stories(retire).unwrap();
        assert!(m.region(id).is_none());
        assert!(snapshot.region(id).is_some());
        assert_eq!(
            snapshot.page_setup().header_body_boundary,
            crate::PageBodyBoundary::Fixed
        );
    }
    #[test]
    fn g258_foreign_duplicate_unused_and_invalid_root_inputs_are_atomic() {
        let mut m = RichDocModel::new();
        let mut other = RichDocModel::new();
        let id = other.create_region(Vec::new()).unwrap();
        let foreign = other.region_source(id).unwrap();
        for which in 0..5 {
            let version = m.version();
            let mut plan = DocRootStoryPlan::default();
            match which {
                0 => {
                    plan.sources = vec![DocSectionStorySource::Existing(foreign.clone())];
                    plan.bindings = vec![binding(0, None)];
                }
                1 => {
                    plan.sources = vec![DocSectionStorySource::Blank];
                    plan.bindings = vec![binding(0, None), binding(0, None)];
                }
                2 => {
                    plan.sources = vec![DocSectionStorySource::Blank];
                }
                3 => {
                    plan.bindings = vec![DocRootStoryBinding::new(
                        PageRegionRole::Footer,
                        None,
                        DocRootStoryChoice::Inherit,
                    )];
                }
                _ => {
                    plan.sources = vec![DocSectionStorySource::Blank];
                    plan.bindings = vec![DocRootStoryBinding::new(
                        PageRegionRole::Footer,
                        None,
                        DocRootStoryChoice::Source(
                            0,
                            PageRegionSettings::default().with_body_gap(f32::NAN),
                        ),
                    )];
                }
            }
            assert!(m.author_root_stories(plan).is_err());
            assert_eq!(m.version(), version);
            assert!(m.page_region_sources().is_empty());
        }
        let original = m.create_region(Vec::new()).unwrap();
        let fresh = RichDocModel::new().create_region(Vec::new()).unwrap();
        assert_eq!(
            original, fresh,
            "failed plans allocate no live original identities"
        );
    }
}
