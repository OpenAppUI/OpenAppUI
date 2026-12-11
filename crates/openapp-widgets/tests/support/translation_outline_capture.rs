//! Independent stock fixture recipe for the ordered native outline reference.
//! No observed Painter operation contributes to a recipe or clip expectation.
use openapp_geo::{
    space::{Committed, Content, Local, Point, Rect, Window},
    Affine, WidgetId,
};
use openapp_paint::{Paint, Stroke};
use openapp_style::{
    defaults, resolve_style_slots, AccessibilityPreferences, ButtonVariantKind, StyleProps,
    StyleSlots,
};
use openapp_widget::Runtime;
use openapp_widgets::pseudo_state_paint::PseudoStateRead;
#[path = "translation_outline_evidence.rs"]
mod evidence;
use crate::canonical_outline_reference::{
    self as reference, Capture, ClipGeometry, ClipOp, ComponentSpec,
};

use crate::style_support::roster::CanonicalOutlineRecipe as StockOutlineRecipe;

/// The fixture's declared scroll bracket, not a captured painter clip. The
/// translation sweep uses full-window body rectangles and an explicit offset.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DeclaredViewport {
    pub body: Rect<Committed>,
    pub offset: Point<Content>,
}

pub(crate) struct DeclarationInput<'a> {
    pub recipe: StockOutlineRecipe,
    pub fixture_root: Option<WidgetId>,
    pub viewports: &'a [DeclaredViewport],
    pub size: (u32, u32),
    pub scale_factor: f32,
    pub evidence_placement: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StockDeclaration {
    pub spec: ComponentSpec,
    pub identity: OwnerIdentity,
    pub owner: WidgetId,
    pub committed_owner: Rect<Committed>,
    pub native_owner: Rect<Window>,
    pub recipe: StockOutlineRecipe,
    pub wash_present: bool,
    pub evidence_placement: &'static str,
}
impl StockDeclaration {
    pub(crate) fn into_capture(self, frame: Capture) -> StockCapture {
        StockCapture {
            frame,
            identity: self.identity,
            owner: self.owner,
            committed_owner: self.committed_owner,
            native_owner: self.native_owner,
            recipe: self.recipe,
            wash_present: self.wash_present,
            evidence_placement: self.evidence_placement,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OwnerIdentity {
    pub child_path: Vec<usize>,
    pub actual_type: String,
}

pub(crate) struct StockCapture {
    pub frame: Capture,
    pub identity: OwnerIdentity,
    pub owner: WidgetId,
    pub committed_owner: Rect<Committed>,
    pub native_owner: Rect<Window>,
    pub recipe: StockOutlineRecipe,
    pub wash_present: bool,
    pub evidence_placement: &'static str,
}

fn owner_path(
    runtime: &Runtime,
    root: WidgetId,
    owner: WidgetId,
) -> Result<Option<OwnerIdentity>, String> {
    let arena = runtime.arena();
    let mut pending = vec![(root, Vec::new())];
    let mut visited = std::collections::HashSet::new();
    let mut matches = Vec::new();
    while let Some((id, path)) = pending.pop() {
        if !visited.insert(id) {
            return Err(format!("outline fixture has repeated/cyclic owner {id:?}"));
        }
        let widget = arena
            .get(id)
            .ok_or_else(|| format!("outline fixture has retired owner {id:?}"))?;
        if id == owner {
            matches.push(OwnerIdentity {
                child_path: path.clone(),
                actual_type: widget.type_name().to_owned(),
            });
        }
        let mut children = Vec::new();
        widget.children(&mut children);
        for (index, child) in children.into_iter().enumerate() {
            let mut next = path.clone();
            next.push(index);
            pending.push((child, next));
        }
    }
    if matches.len() > 1 {
        return Err(format!(
            "focused outline owner {owner:?} occurs {} times under fixture {root:?}",
            matches.len()
        ));
    }
    Ok(matches.pop())
}

pub(crate) fn declaration(
    runtime: &Runtime,
    input: DeclarationInput<'_>,
) -> Result<Option<StockDeclaration>, String> {
    if input.scale_factor != 1.0 || runtime.scale_factor() != input.scale_factor {
        return Err("stock translation reference requires the declared unit-scale fixture".into());
    }
    if runtime.direction().is_rtl() {
        return Err("stock translation reference requires its declared LTR fixture".into());
    }
    let Some(owner) = runtime.focus().focused().map(|handle| handle.id()) else {
        return Ok(None);
    };
    let pseudo = PseudoStateRead::read_arena(&runtime.arena(), owner);
    if !pseudo.focus_ring() {
        return Ok(None);
    }
    let fixture_root = input
        .fixture_root
        .ok_or("focused outline has no declared mounted fixture root")?;
    if runtime.arena().get(owner).is_none() {
        return Err("focused outline owner is not live".into());
    }
    let Some(identity) = owner_path(runtime, fixture_root, owner)? else {
        return Ok(None);
    };
    let committed_owner = runtime
        .bounds_for_test_support()
        .get(owner)
        .ok_or("focused owner has no committed allocation")?;
    let native_owner = runtime
        .native_allocation_for_test(owner)
        .ok_or("focused owner has no live native mapping")?;
    let theme = runtime.app_theme_for_test();
    let outline = defaults::focus_outline(&theme).resolve(&theme);
    let fixture_native = runtime
        .native_allocation_for_test(fixture_root)
        .ok_or("outline fixture has no native allocation")?;
    // Eligibility comes from geometry in both declared placements. Fully
    // contained controls keep the original native comparison, including any
    // other focusable descendants whose stock recipe is not this component.
    let origin_reference = Rect::<Window>::new(
        native_owner.origin.x - fixture_native.origin.x,
        native_owner.origin.y - fixture_native.origin.y,
        native_owner.size.width,
        native_owner.size.height,
    );
    let clipped = |bounds: Rect<Window>| {
        let ring = openapp_paint::snap_stroke_rect(
            outline.ring_rect(bounds, 0.0).0,
            input.scale_factor,
            outline.stroke_width(),
        );
        let half = outline.stroke_width() * 0.5;
        ring.origin.x - half <= 0.0
            || ring.origin.y - half <= 0.0
            || ring.origin.x + ring.size.width + half >= input.size.0 as f32
            || ring.origin.y + ring.size.height + half >= input.size.1 as f32
    };
    if !clipped(origin_reference) && !clipped(native_owner) {
        return Ok(None);
    }
    let mut ctm = Affine::IDENTITY;
    let mut raw_clips = Vec::new();
    for viewport in input.viewports {
        // The known sweep viewport is exactly the native canvas. Other
        // clip contracts need explicit recipe extension, never observed data.
        let native_origin = ctm.transform_point(viewport.body.origin);
        if native_origin.x != 0.0
            || native_origin.y != 0.0
            || viewport.body.size.width != input.size.0 as f32
            || viewport.body.size.height != input.size.1 as f32
        {
            return Err(format!(
                "undeclared non-window stock viewport: {viewport:?}"
            ));
        }
        raw_clips.push(ClipOp {
            ctm,
            geometry: ClipGeometry::Rect(viewport.body),
        });
        ctm = ctm.compose(Affine::translate(-viewport.offset.x, -viewport.offset.y));
    }
    let projected = ctm.transform_point(committed_owner.origin);
    if projected.x != native_owner.origin.x
        || projected.y != native_owner.origin.y
        || committed_owner.size != native_owner.size
    {
        return Err(format!("stock owner mapping differs from declared placement: committed={committed_owner:?}, native={native_owner:?}, expected={ctm:?}"));
    }
    let parent = runtime.theme_for_test();
    let states = pseudo.states();
    let fallback = match input.recipe {
        StockOutlineRecipe::StockPill => defaults::chip_slots(
            &theme,
            defaults::ChipVariantKind::Filled,
            defaults::chip_ground(defaults::ChipVariantKind::Filled),
        ),
        StockOutlineRecipe::StockPrimaryButton => {
            defaults::button_slots(&theme, ButtonVariantKind::Primary)
        }
    };
    let computed = resolve_style_slots(
        &parent,
        &StyleSlots::<StyleProps>::default(),
        &fallback,
        AccessibilityPreferences::signal().get(),
        states,
    );
    let wash_present = computed.wash_ink(&theme).a() != 0;
    let radius = match input.recipe {
        StockOutlineRecipe::StockPill => committed_owner.size.height / 2.0,
        StockOutlineRecipe::StockPrimaryButton => theme.radius.lg,
    };
    let local = Rect::<Local> {
        origin: Point::new(0.0, 0.0),
        size: committed_owner.size,
    };
    let (target, radius) = outline.ring_rect(local, radius);
    // Filled pill: surface fill, optional wash, outline, then label.
    // Primary text button: fill, optional wash, one paragraph, outline.
    let prefix = match input.recipe {
        StockOutlineRecipe::StockPill => 1,
        StockOutlineRecipe::StockPrimaryButton => 2,
    };
    let spec = ComponentSpec {
        owner,
        owner_bounds: committed_owner,
        native_owner,
        expected_ctm: ctm,
        expected_clips: Vec::new(),
        expected_raw_clips: raw_clips,
        expected_layers: Vec::new(),
        target,
        radius,
        stroke: Stroke::default().with_width(outline.stroke_width()),
        paint: Paint::Solid(outline.color),
        scale_factor: input.scale_factor,
        expected_count: 1,
        expected_owner_stroke_count: 1,
        expected_draw_ordinals: vec![prefix + usize::from(wash_present)],
    };
    Ok(Some(StockDeclaration {
        spec,
        identity,
        owner,
        committed_owner,
        native_owner,
        recipe: input.recipe,
        wash_present,
        evidence_placement: input.evidence_placement,
    }))
}

pub(crate) fn compare(
    a: &StockCapture,
    b: &StockCapture,
    original_compare: impl Fn(&[u8], &[u8]) -> bool,
) -> Result<(), String> {
    if a.recipe != b.recipe || a.identity != b.identity || a.wash_present != b.wash_present {
        return Err(format!(
            "stock owner/recipe changed across placements: {:?}/{:?} vs {:?}/{:?}",
            a.recipe, a.identity, b.recipe, b.identity
        ));
    }
    let verdict = reference::compare(&a.frame, &b.frame, original_compare);
    evidence::record(a, b, &verdict)?;
    verdict
}
