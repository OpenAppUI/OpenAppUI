//! Receipt validation for a single real native frame; no replay or seed pixels.
use super::*;

pub(crate) struct FrameReceipt {
    size: (u32, u32),
    frame_cleared: bool,
    spec: Option<ComponentSpec>,
    submitted: Vec<Observation>,
    raw_states: Vec<String>,
    errors: Vec<String>,
    owner_ink: usize,
    components: usize,
    owner_strokes: usize,
    submission_damage: Vec<Vec<Vec<Rect<Window>>>>,
    relevant_ink: Vec<ink_order::PendingInk>,
    damage_clips: Vec<Vec<Rect<Window>>>,
    damage_clip_transforms: Vec<Affine>,
    clears: Vec<State>,
}
#[derive(Clone)]
pub(crate) struct ValidatedFrame {
    spec: ComponentSpec,
    size: (u32, u32),
    submitted: Vec<Observation>,
    raw_states: Vec<String>,
    relevant_ink: Vec<ink_order::RelevantInk>,
}

/// Borrow the actual harness painter and two persistent companion painters.
/// `frame_cleared` declares a surface lifecycle clear outside Runtime::paint.
pub(crate) fn record_frame(
    size: (u32, u32),
    frame_cleared: bool,
    spec: Option<ComponentSpec>,
    actual: &mut dyn Painter,
    omitted: &mut dyn Painter,
    canonical: &mut dyn Painter,
    draw: impl FnOnce(&mut dyn Painter),
) -> FrameReceipt {
    let mut recorder = Recorder {
        actual,
        omitted,
        canonical,
        size,
        spec,
        deferred_damage: true,
        damage_clips: Vec::new(),
        damage_clip_transforms: Vec::new(),
        clears: Vec::new(),
        state: State {
            ctm: Affine::IDENTITY,
            clips: Vec::new(),
            layers: Vec::new(),
        },
        stack: Vec::new(),
        submitted: Vec::new(),
        raw_states: Vec::new(),
        errors: Vec::new(),
        submission_damage: Vec::new(),
        relevant_ink: Vec::new(),
        draw_ordinal: 0,
        global_ordinal: 0,
        component_count: 0,
        owner_stroke_count: 0,
    };
    draw(&mut recorder);
    if !recorder.stack.is_empty() {
        recorder
            .errors
            .push("unbalanced state stack at frame end".into());
    }
    FrameReceipt {
        size,
        frame_cleared,
        spec: recorder.spec,
        submitted: recorder.submitted,
        raw_states: recorder.raw_states,
        errors: recorder.errors,
        owner_ink: recorder.draw_ordinal,
        components: recorder.component_count,
        owner_strokes: recorder.owner_stroke_count,
        submission_damage: recorder.submission_damage,
        relevant_ink: recorder.relevant_ink,
        damage_clips: recorder.damage_clips,
        damage_clip_transforms: recorder.damage_clip_transforms,
        clears: recorder.clears,
    }
}
fn window(size: (u32, u32)) -> Rect<Window> {
    Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32)
}
fn enclosing(points: [Point<Window>; 4]) -> Rect<Window> {
    let x = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    Rect::new(x, y, right - x, bottom - y)
}
pub(super) fn footprint(spec: &ComponentSpec) -> Rect<Window> {
    let r = openapp_paint::snap_stroke_rect(
        translated(spec.target, spec.owner_bounds),
        spec.scale_factor,
        spec.stroke.width,
    );
    let reach = spec.stroke.width * 0.5 + 1.0 / spec.scale_factor;
    enclosing(quad(
        spec.expected_ctm,
        Rect::new(
            r.origin.x - reach,
            r.origin.y - reach,
            r.size.width + 2.0 * reach,
            r.size.height + 2.0 * reach,
        ),
    ))
}
pub(super) fn clear_touches(state: &State, footprint: Rect<Window>, canvas: Rect<Window>) -> bool {
    if !canvas.intersects(footprint) {
        return false;
    }
    // A bounding-box test is conservative ONLY for deciding to demand repaint:
    // it never authorizes omission/carry in an uncertain overlapping clip.
    for clip in &state.clips {
        let overlaps = match &clip.geometry {
            ClipGeometry::Rect(r) | ClipGeometry::RRect(r, _) => {
                enclosing(quad(clip.ctm, *r)).intersects(footprint)
            }
            ClipGeometry::Damage(rects) => {
                // The native backend ignores empty/all-degenerate unions.
                // Identity native damage uses outward pixel edges, not the
                // unsnapped source boxes. Unsupported states cannot prove
                // that foreign ink or a clear missed the component.
                if clip.ctm != Affine::IDENTITY
                    || rects.iter().any(|r| {
                        [
                            r.origin.x,
                            r.origin.y,
                            r.size.width,
                            r.size.height,
                            r.origin.x + r.size.width,
                            r.origin.y + r.size.height,
                        ]
                        .iter()
                        .any(|v| !v.is_finite())
                    })
                {
                    true
                } else {
                    let mut any = false;
                    let mut touches = false;
                    for r in rects {
                        if r.size.width <= 0.0 || r.size.height <= 0.0 {
                            continue;
                        }
                        any = true;
                        let left = r.origin.x.floor();
                        let top = r.origin.y.floor();
                        let right = (r.origin.x + r.size.width).ceil();
                        let bottom = (r.origin.y + r.size.height).ceil();
                        touches |= Rect::<Window>::new(left, top, right - left, bottom - top)
                            .intersects(footprint);
                    }
                    !any || touches
                }
            }
        };
        if !overlaps {
            return false;
        }
    }
    true
}

/// Exact unit-scale form of SkiaPainter::clip_to_damage_rects: outward
/// floor/ceil in native pixels, not an AA tolerance or shape-based mask.
pub(super) fn damage_operator(
    spec: &ComponentSpec,
    damage: &[Rect<Window>],
) -> Result<Vec<Rect<Local>>, String> {
    let [a, b, c, d, tx, ty] = spec.expected_ctm.as_array();
    if spec.scale_factor != 1.0
        || [a, b, c, d] != [1.0, 0.0, 0.0, 1.0]
        || !tx.is_finite()
        || !ty.is_finite()
        || tx.fract() != 0.0
        || ty.fract() != 0.0
    {
        return Err(
            "native damage operator requires declared unit-scale integer translation".into(),
        );
    }
    let stroke = openapp_paint::snap_stroke_rect(
        translated(spec.target, spec.owner_bounds),
        1.0,
        spec.stroke.width,
    );
    let basis = map_point(spec.expected_ctm, stroke.origin);
    if basis.x.fract() != 0.0
        || basis.y.fract() != 0.0
        || basis.x.abs() > 4_194_304.0
        || basis.y.abs() > 4_194_304.0
    {
        return Err(
            "native damage operator requires an integer declared snapped-stroke basis".into(),
        );
    }
    let area = footprint(spec);
    let mut normalized = Vec::new();
    for r in damage {
        let edges = [
            r.origin.x,
            r.origin.y,
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        ];
        if edges
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 4_194_304.0)
            || r.size.width <= 0.0
            || r.size.height <= 0.0
        {
            return Err("invalid or unsupported native damage arm".into());
        }
        let [left, top, right, bottom] = [
            edges[0].floor(),
            edges[1].floor(),
            edges[2].ceil(),
            edges[3].ceil(),
        ];
        // Strict separation only. A touching edge is retained; uncertain
        // geometry never receives an exemption. Nothing changes on canvases.
        if right < area.origin.x
            || bottom < area.origin.y
            || left > area.origin.x + area.size.width
            || top > area.origin.y + area.size.height
        {
            continue;
        }
        normalized.push(Rect::<Local>::new(
            left - basis.x,
            top - basis.y,
            right - left,
            bottom - top,
        ));
    }
    normalized.sort_by(|a, b| {
        a.origin
            .x
            .total_cmp(&b.origin.x)
            .then(a.origin.y.total_cmp(&b.origin.y))
            .then(a.size.width.total_cmp(&b.size.width))
            .then(a.size.height.total_cmp(&b.size.height))
    });
    normalized.dedup();
    Ok(normalized)
}

impl FrameReceipt {
    /// Dynamic damage comes from the runtime after the actual frame, never
    /// from the recorder as its own expected value. Stable recipe excludes it.
    pub(crate) fn validate(
        self,
        post_spec: Option<&ComponentSpec>,
        native_damage: &[Rect<Window>],
        previous: Option<&ValidatedFrame>,
    ) -> Result<Option<ValidatedFrame>, String> {
        if !self.errors.is_empty() {
            return Err(self.errors.join("; "));
        }
        if self.spec.as_ref() != post_spec {
            return Err("stock declaration changed during native frame".into());
        }
        if self
            .damage_clip_transforms
            .iter()
            .any(|ctm| *ctm != Affine::IDENTITY)
        {
            return Err("native damage clip installed outside the declared native basis".into());
        }
        if self.damage_clips.len() > 1 {
            return Err("unexpected multiple frame-damage clip calls".into());
        }
        if let Some(actual) = self.damage_clips.first() {
            if actual != native_damage {
                return Err(format!("native damage clip differs from runtime publication: actual={actual:?}, published={native_damage:?}"));
            }
        } else if !native_damage.is_empty() && native_damage != [window(self.size)] {
            return Err(format!(
                "runtime published partial damage but painter omitted its clip: {native_damage:?}"
            ));
        }
        let Some(spec) = self.spec else {
            return Ok(None);
        };
        if spec.scale_factor != 1.0 {
            return Err("ordered outline fixture requires unit scale".into());
        }
        solid(&spec.paint)?;
        if !spec.scale_factor.is_finite()
            || spec.scale_factor <= 0.0
            || !spec.radius.is_finite()
            || !spec.stroke.width.is_finite()
            || spec.stroke.width <= 0.0
        {
            return Err("invalid canonical stroke metrics".into());
        }
        let area = footprint(&spec);
        let touched = self.frame_cleared
            || self.owner_ink != 0
            || !self.relevant_ink.is_empty()
            || native_damage.iter().any(|r| r.intersects(area))
            || self
                .clears
                .iter()
                .any(|state| clear_touches(state, area, window(self.size)));
        if self.components == 0 {
            if touched {
                return Err(
                    "native frame touched declared component but emitted no outline".into(),
                );
            }
            let previous =
                previous.ok_or("cannot carry an outline that has never been validated")?;
            if previous.spec != spec || previous.size != self.size {
                return Err("changed declaration cannot carry old component without redraw".into());
            }
            return Ok(Some(previous.clone()));
        }
        validate_count(&spec, self.components, self.owner_strokes)?;
        let mut submitted = self.submitted;
        // Global publication equality does not establish clip timing. Each
        // submission must have consumed the published partial union already.
        if self.submission_damage.len() != submitted.len() {
            return Err("stroke damage-state accounting mismatch".into());
        }
        for (op, active) in submitted.iter_mut().zip(self.submission_damage) {
            if !native_damage.is_empty()
                && native_damage != [window(self.size)]
                && (active.len() != 1 || active[0].as_slice() != native_damage)
            {
                return Err(
                    "published partial damage was not active when the stroke was emitted".into(),
                );
            }
            if active.len() > 1 {
                return Err("multiple damage operators active at one stroke".into());
            }
            if let Some(damage) = active.first() {
                if damage.as_slice() != [window(self.size)] {
                    op.clips
                        .push(Clip::OwnerDamage(damage_operator(&spec, damage)?));
                }
            }
        }
        let relevant_ink =
            ink_order::normalize(&spec, self.size, self.relevant_ink, Some(native_damage))?;
        Ok(Some(ValidatedFrame {
            spec,
            size: self.size,
            submitted,
            raw_states: self.raw_states,
            relevant_ink,
        }))
    }
}
impl ValidatedFrame {
    /// Readbacks are supplied by the actual harness lane and the two companion
    /// native frame states after their real frame-end lifecycle.
    pub(crate) fn capture(
        &self,
        actual: Vec<u8>,
        omitted: Vec<u8>,
        canonical: Vec<u8>,
    ) -> Result<Capture, String> {
        let expected = self.size.0 as usize * self.size.1 as usize * 4;
        if actual.len() != expected || omitted.len() != expected || canonical.len() != expected {
            return Err("retained frame length mismatch".into());
        }
        if actual != canonical {
            return Err("actual native frame differs from ordered canonical companion".into());
        }
        if actual == omitted {
            return Err("declared retained component contributed no visible artwork".into());
        }
        let area = footprint(&self.spec);
        let canvas = window(self.size);
        let component_clipped = area.origin.x < 0.0
            || area.origin.y < 0.0
            || area.origin.x + area.size.width > canvas.size.width
            || area.origin.y + area.size.height > canvas.size.height;
        Ok(Capture {
            actual,
            omitted,
            canonical,
            size: self.size,
            component_clipped,
            submitted: self.submitted.clone(),
            raw_states: self.raw_states.clone(),
            relevant_ink: self.relevant_ink.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_paint::test_support::MockPainter;
    fn spec() -> ComponentSpec {
        ComponentSpec {
            owner: WidgetId::from_raw(std::num::NonZeroU64::new(998_021).unwrap()),
            owner_bounds: Rect::new(20.0, 20.0, 20.0, 20.0),
            native_owner: Rect::new(20.0, 20.0, 20.0, 20.0),
            expected_ctm: Affine::IDENTITY,
            expected_clips: Vec::new(),
            expected_raw_clips: Vec::new(),
            expected_layers: Vec::new(),
            target: Rect::new(-3.0, -3.0, 26.0, 26.0),
            radius: 5.0,
            stroke: Stroke::default().with_width(2.0),
            paint: Paint::Solid(Color::rgb(0, 105, 219)),
            scale_factor: 1.0,
            expected_count: 1,
            expected_owner_stroke_count: 1,
            expected_draw_ordinals: vec![0],
        }
    }
    fn frame(
        spec: &ComponentSpec,
        cleared: bool,
        draw: impl FnOnce(&mut dyn Painter),
    ) -> FrameReceipt {
        let (mut a, mut b, mut c) = (MockPainter::new(), MockPainter::new(), MockPainter::new());
        record_frame(
            (100, 100),
            cleared,
            Some(spec.clone()),
            &mut a,
            &mut b,
            &mut c,
            draw,
        )
    }
    fn initial(spec: &ComponentSpec) -> ValidatedFrame {
        frame(spec, true, |p| {
            let _owner = openapp_signals::SignalRuntime::push_widget_tracking(
                spec.owner,
                openapp_signals::FieldTag::PaintOnly,
            );
            let r = openapp_paint::snap_stroke_rect(
                translated(spec.target, spec.owner_bounds),
                1.0,
                2.0,
            );
            p.stroke_rrect(r, spec.radius, &spec.paint, &spec.stroke);
        })
        .validate(Some(spec), &[], None)
        .unwrap()
        .unwrap()
    }
    #[test]
    fn untouched_idle_frame_carries_only_validated_unchanged_component() {
        let spec = spec();
        let previous = initial(&spec);
        let current = frame(&spec, false, |_| {})
            .validate(Some(&spec), &[], Some(&previous))
            .unwrap()
            .unwrap();
        assert_eq!(current.spec, previous.spec);
        assert_eq!(current.submitted, previous.submitted);
        assert!(frame(&spec, false, |_| {})
            .validate(Some(&spec), &[], None)
            .is_err());
    }
    #[test]
    fn damage_touch_without_component_emission_is_rejected() {
        let spec = spec();
        let previous = initial(&spec);
        let result = frame(&spec, false, |_| {}).validate(
            Some(&spec),
            &[window((100, 100))],
            Some(&previous),
        );
        assert!(matches!(result,Err(ref e) if e.contains("touched declared component")));
    }
    #[test]
    fn changed_recipe_without_redraw_cannot_carry_old_component() {
        let mut spec = spec();
        let previous = initial(&spec);
        spec.radius += 1.0;
        let result = frame(&spec, false, |_| {}).validate(Some(&spec), &[], Some(&previous));
        assert!(matches!(result,Err(ref e) if e.contains("changed declaration")));
    }
    #[test]
    fn foreign_ink_over_retained_ring_requires_component_redraw() {
        let spec = spec();
        let previous = initial(&spec);
        let result = frame(&spec, false, |p| {
            let foreign = WidgetId::from_raw(std::num::NonZeroU64::new(998_022).unwrap());
            let _owner = openapp_signals::SignalRuntime::push_widget_tracking(
                foreign,
                openapp_signals::FieldTag::PaintOnly,
            );
            p.fill_rect(
                Rect::new(17.0, 20.0, 2.0, 10.0),
                &Paint::Solid(Color::rgb(10, 20, 30)),
            );
        })
        .validate(Some(&spec), &[], Some(&previous));
        assert!(
            result.is_err(),
            "foreign ink over the ring cannot silently carry its old validation"
        );
    }
    #[test]
    fn empty_native_damage_clip_cannot_hide_foreign_ring_ink() {
        let spec = spec();
        let previous = initial(&spec);
        let result = frame(&spec, false, |p| {
            // Skia's empty damage union is a no-op, not an empty clipping region.
            p.clip_to_damage_rects(&[]);
            let foreign = WidgetId::from_raw(std::num::NonZeroU64::new(998_022).unwrap());
            let _owner = openapp_signals::SignalRuntime::push_widget_tracking(
                foreign,
                openapp_signals::FieldTag::PaintOnly,
            );
            p.fill_rect(
                Rect::new(17.0, 20.0, 2.0, 10.0),
                &Paint::Solid(Color::rgb(10, 20, 30)),
            );
        })
        .validate(Some(&spec), &[], Some(&previous));
        assert!(
            matches!(result,Err(ref e) if e.contains("touched declared component")),
            "a native no-op damage clip must not hide a foreign repaint over the retained ring"
        );
    }
    #[test]
    fn external_surface_clear_requires_component_redraw() {
        let spec = spec();
        let previous = initial(&spec);
        let result = frame(&spec, true, |_| {}).validate(Some(&spec), &[], Some(&previous));
        assert!(matches!(result,Err(ref e) if e.contains("touched declared component")));
    }
    #[test]
    fn recorder_damage_cannot_supply_its_own_expected_publication() {
        let spec = spec();
        let previous = initial(&spec);
        let observed = Rect::<Window>::new(70.0, 70.0, 10.0, 10.0);
        let published = Rect::<Window>::new(80.0, 80.0, 10.0, 10.0);
        let result = frame(&spec, false, |p| p.clip_to_damage_rects(&[observed])).validate(
            Some(&spec),
            &[published],
            Some(&previous),
        );
        assert!(matches!(result,Err(ref e) if e.contains("differs from runtime publication")));
    }

    fn damage_observation(damage: &[Rect<Window>], shift: (f32, f32)) -> ValidatedFrame {
        let mut spec = spec();
        spec.owner_bounds.origin.x += shift.0;
        spec.owner_bounds.origin.y += shift.1;
        spec.native_owner.origin.x += shift.0;
        spec.native_owner.origin.y += shift.1;
        frame(&spec, false, |p| {
            p.save();
            p.clip_to_damage_rects(damage);
            let _owner = openapp_signals::SignalRuntime::push_widget_tracking(
                spec.owner,
                openapp_signals::FieldTag::PaintOnly,
            );
            let r = openapp_paint::snap_stroke_rect(
                translated(spec.target, spec.owner_bounds),
                1.0,
                2.0,
            );
            p.stroke_rrect(r, spec.radius, &spec.paint, &spec.stroke);
            p.restore();
        })
        .validate(Some(&spec), damage, None)
        .unwrap()
        .unwrap()
    }
    #[test]
    fn native_raster_aliases_normalize_at_declared_snapped_stroke_origin() {
        let a = damage_observation(&[Rect::new(15.0, 15.0, 43.34, 38.800003)], (0.0, 0.0));
        let b = damage_observation(
            &[Rect::new(165.0, 125.0, 43.339996, 38.800003)],
            (150.0, 110.0),
        );
        assert_eq!(
            a.submitted, b.submitted,
            "backend floor/ceil operators are exactly identical after integer placement"
        );
    }
    #[test]
    fn strictly_disjoint_native_union_arm_does_not_change_component_clip_operator() {
        let a = damage_observation(&[Rect::new(15.0, 15.0, 30.0, 30.0)], (0.0, 0.0));
        let b = damage_observation(
            &[
                Rect::new(15.0, 15.0, 30.0, 30.0),
                Rect::new(87.0, -1.0, 14.0, 102.0),
            ],
            (0.0, 0.0),
        );
        assert_eq!(
            a.submitted, b.submitted,
            "disjoint scrollbar arm cannot affect the independently bounded component"
        );
    }
    #[test]
    fn one_pixel_native_clip_cut_is_not_discarded() {
        let a = damage_observation(&[Rect::new(17.0, 15.0, 28.0, 30.0)], (0.0, 0.0));
        let b = damage_observation(&[Rect::new(18.0, 15.0, 27.0, 30.0)], (0.0, 0.0));
        assert_ne!(
            a.submitted, b.submitted,
            "a one-pixel inward cut through the stroke must remain primary metadata"
        );
    }
}
