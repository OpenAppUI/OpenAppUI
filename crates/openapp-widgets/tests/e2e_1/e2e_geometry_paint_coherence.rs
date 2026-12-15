//! ===========================================================================
//! **Geometry ⇄ paint ⇄ hit-test COHERENCE, end-to-end through the runtime.**
//! ===========================================================================
//!
//! The source-reconciled census supplies every identity and original fixture.
//! Inline fixtures are observed before/after resize and after a forced 24px
//! layout displacement with unchanged available extent. Whole-frame ink must
//! fit the actual owner's declared paint overflow (plus the existing 2px AA
//! allowance), and an actual non-clear allocation-interior pixel must hit it.
//! Sparse content need not expand merely because its allocation grows.
//!
//! Popup bodies open through the normal visible producer. A hidden closed
//! frame must be clear, then hiding the opener after opening must preserve the
//! real body's identity, allocation and exact interior pixels. Only after that
//! check does the entire isolated frame serve as its ink observation. Tooltip
//! presenters must remain nonintercepting while their actual origin still hits.
//!
//! Every disagreement is a failure line naming the widget, the fact that
//! broke, and the measured ink / bounds. There is no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, row};

use crate::common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};
const BIG: Size = Size {
    width: 480.0,
    height: 360.0,
};
/// Offsets that keep the widget away from the window origin, so a widget that
/// paints at (0, 0) instead of its bounds is caught.
const INSET: f32 = 40.0;
/// Anti-alias slack in logical pixels: a 1 px border stroke on a FRACTIONAL
/// bounds edge (TextField lays out 27.6 px tall) inks one partial row past
/// the edge. Gross overflow (a shadow, a mis-anchored paint) is far larger.
const AA_SLACK: f32 = 2.0;

use crate::style_support::census::GeometryCase as Case;

fn roster() -> Vec<Case> {
    crate::style_support::census::geometry()
}

// ─────────────────────────────────────────────────────────────────────────────
// THE PROBE
// ─────────────────────────────────────────────────────────────────────────────

struct OffsetSpacer(Signal<f32>, bool);
impl OffsetSpacer {
    fn extent(&self) -> Size {
        let n = self.0.get();
        if self.1 {
            Size {
                width: n,
                height: 0.0,
            }
        } else {
            Size {
                width: 0.0,
                height: n,
            }
        }
    }
}
impl openapp_widget::Renderable for OffsetSpacer {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OffsetSpacer {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let size = self.extent();
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(size.width))
            .with_height(openapp_style::Dimension::Px(size.height))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::fixed_spacer(0.0))
    }
}

/// The allocation source belongs to the fixture, independently of a spacer's
/// accidental cross-axis floor or the widget's natural/hug size. Resize changes
/// this actual layout declaration; displacement leaves it unchanged.
struct GeometryFixtureFrame {
    inner: openapp_widgets::Column,
    extent: Signal<Size>,
}
impl openapp_widget::Renderable for GeometryFixtureFrame {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GeometryFixtureFrame {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        Widget::children(&self.inner, out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.inner.register_children(arena);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let size = self.extent.get();
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(size.width))
            .with_height(openapp_style::Dimension::Px(size.height))
    }
}
fn mount(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    mount_movable(build).0
}
fn mount_movable(
    build: fn() -> Box<dyn Widget>,
) -> (HeadlessHarness<WidgetApp>, Signal<f32>, Signal<Size>) {
    let inset = Signal::new(INSET);
    let observed = inset.clone();
    let extent = Signal::new(Size {
        width: WIN.width - INSET * 2.0,
        height: WIN.height - INSET * 2.0,
    });
    let dimensions = extent.clone();
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            row().child(OffsetSpacer(inset.clone(), true)).child(
                column()
                    .child(OffsetSpacer(inset.clone(), false))
                    .child(GeometryFixtureFrame {
                        inner: openapp_widgets::column()
                            .align(openapp_layout::AlignItems::Stretch)
                            .child(build()),
                        extent: extent.clone(),
                    }),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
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
    (h, observed, dimensions)
}

/// Bounding box of every pixel that differs from the window clear color
/// (read at the top-left corner, which no widget reaches), as `[x0, y0, x1, y1)`
/// in logical pixels (scale factor 1).
fn ink_bbox(h: &mut HeadlessHarness<WidgetApp>) -> Option<(u32, u32, u32, u32)> {
    let (w, height) = h.physical_size();
    ink_bbox_in(h, (0, 0, w, height))
}
fn ink_bbox_in(
    h: &mut HeadlessHarness<WidgetApp>,
    visible: (u32, u32, u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let (w, hgt) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let bg = [rgba[0], rgba[1], rgba[2]];
    let row = w as usize * 4;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in visible.1..visible.3.min(hgt) {
        for x in visible.0..visible.2.min(w) {
            let o = y as usize * row + x as usize * 4;
            if [rgba[o], rgba[o + 1], rgba[o + 2]] != bg {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x0 != u32::MAX).then_some((x0, y0, x1, y1))
}

fn bbox_center(b: (u32, u32, u32, u32)) -> Point {
    Point::new((b.0 + b.2) as f32 / 2.0, (b.1 + b.3) as f32 / 2.0)
}

/// The hit-chain entry for the roster widget under `p`, matched on the
/// `type_name` path segment (`…::Button` / `…::TabPanel<u8>`).
fn find_target(
    h: &HeadlessHarness<WidgetApp>,
    p: Point,
    segment: &str,
) -> Option<(WidgetId, Rect)> {
    // `Widget::type_name` is the SHORT type name for the shipped widgets
    // (`"Button"`, `"TabPanel<u8>"`); tolerate a path prefix anyway.
    h.hit_chain(p).into_iter().find_map(|e| {
        let head = e.type_name.split('<').next().unwrap_or(e.type_name);
        let short = head.rsplit("::").next().unwrap_or(head);
        (short == segment).then_some((e.widget, e.bounds))
    })
}

fn bbox_inside(b: (u32, u32, u32, u32), r: Rect, slack: f32) -> bool {
    b.0 as f32 + slack >= r.origin.x
        && b.1 as f32 + slack >= r.origin.y
        && b.2 as f32 - slack <= r.origin.x + r.size.width
        && b.3 as f32 - slack <= r.origin.y + r.size.height
}

/// Decorations may overflow only by the owner's production declaration. These
/// fixtures have unit-scale, translation-only ancestors; declared logical
/// insets therefore have the same units as the native allocation.
fn declared_envelope(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bounds: Rect,
) -> Result<Rect, String> {
    let runtime = h
        .app()
        .runtime(h.app().primary_window())
        .ok_or("missing receiving runtime")?;
    let arena = runtime.arena();
    let widget = arena.get(id).ok_or("observed owner retired")?;
    let overflow = widget.paint_overflow();
    if [overflow.left, overflow.top, overflow.right, overflow.bottom]
        .iter()
        .any(|v| !v.is_finite() || *v < 0.0)
    {
        return Err(format!("invalid declared paint overflow {overflow:?}"));
    }
    Ok(Rect::new(
        bounds.origin.x - overflow.left,
        bounds.origin.y - overflow.top,
        bounds.size.width + overflow.left + overflow.right,
        bounds.size.height + overflow.top + overflow.bottom,
    ))
}
/// Rectangle intersection control; actual probes sample non-clear pixels below.
fn interior_ink_center(ink: (u32, u32, u32, u32), bounds: Rect) -> Option<Point> {
    let x0 = (ink.0 as f32).max(bounds.origin.x);
    let y0 = (ink.1 as f32).max(bounds.origin.y);
    let x1 = (ink.2 as f32).min(bounds.origin.x + bounds.size.width);
    let y1 = (ink.3 as f32).min(bounds.origin.y + bounds.size.height);
    (x1 > x0 && y1 > y0).then(|| Point::new((x0 + x1) * 0.5, (y0 + y1) * 0.5))
}
fn observed_ink_owner(
    h: &mut HeadlessHarness<WidgetApp>,
    ink: (u32, u32, u32, u32),
    segment: &str,
) -> Option<(WidgetId, Rect)> {
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let bg = &rgba[..3];
    for y in ink.1..ink.3 {
        for x in ink.0..ink.2 {
            let i = ((y * w + x) * 4) as usize;
            if &rgba[i..i + 3] != bg {
                if let Some(owner) =
                    find_target(h, Point::new(x as f32 + 0.5, y as f32 + 0.5), segment)
                {
                    return Some(owner);
                }
            }
        }
    }
    None
}
fn actual_interior_ink_hits(
    h: &mut HeadlessHarness<WidgetApp>,
    bounds: Rect,
    segment: &str,
    id: WidgetId,
) -> bool {
    let (w, height) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let bg = &rgba[..3];
    for y in bounds.origin.y.max(0.0).ceil() as u32
        ..(bounds.origin.y + bounds.size.height)
            .min(height as f32)
            .floor() as u32
    {
        for x in bounds.origin.x.max(0.0).ceil() as u32
            ..(bounds.origin.x + bounds.size.width).min(w as f32).floor() as u32
        {
            let i = ((y * w + x) * 4) as usize;
            if &rgba[i..i + 3] != bg
                && find_target(h, Point::new(x as f32 + 0.5, y as f32 + 0.5), segment)
                    .map(|(actual, _)| actual)
                    == Some(id)
            {
                return true;
            }
        }
    }
    false
}
fn host_moves_owner(contract: crate::style_support::new_fixture_support::Contract) -> bool {
    use crate::style_support::new_fixture_support::Contract;
    // Window-owned presentation is measured by resize, not a claim that an
    // unrelated inline host's offset controls its native anchor.
    !matches!(
        contract,
        Contract::Presented { .. }
            | Contract::PopupBody { .. }
            | Contract::DetachedTooltip
            | Contract::FindBar
    )
}
fn translated_ink(
    before: (u32, u32, u32, u32),
    after: (u32, u32, u32, u32),
    dx: u32,
    dy: u32,
) -> bool {
    after == (before.0 + dx, before.1 + dy, before.2 + dx, before.3 + dy)
}

#[derive(Debug, Default)]
struct Finding {
    fixture_failure: Option<String>,
    no_ink: bool,
    hit_miss: bool,
    ink_outside: bool,
    stale_after_resize: bool,
    detail: String,
}

fn probe(case: &Case) -> Finding {
    if matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::DetachedTooltip
    ) {
        return probe_noninteractive_overlay(case);
    }
    if needs_body_isolation(case.fixture_contract) {
        return probe_isolated_body(case);
    }
    if matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::EmptyStructure
    ) {
        crate::style_support::new_fixture_support::observe_empty(case.build, case.type_segment);
        let Some(build) = case.nonempty_companion else {
            return Finding {
                fixture_failure: Some(
                    "empty structure lacks its meaningful populated companion".into(),
                ),
                ..Finding::default()
            };
        };
        // The historical empty input was measured above, not replaced. The
        // populated companion must now satisfy the unchanged painted oracle.
        return probe(&Case {
            raster_placement: case.raster_placement,
            name: case.name,
            type_segment: case.type_segment,
            nonempty_companion: None,
            fixture_contract: crate::style_support::new_fixture_support::Contract::Mounted,
            build,
        });
    }
    if matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::StructuralSpace
            | crate::style_support::new_fixture_support::Contract::Nonvisual
    ) {
        let evidence = crate::style_support::new_fixture_support::observe_static(
            case.build,
            case.fixture_contract,
        )
        .expect("a space or nonvisual fixture must execute its committed-extent and ink-invariance contract");
        return Finding {
            detail: format!(
                "measured contract {:?}: {} resized/themed geometry frames",
                evidence.contract, evidence.geometry_frames
            ),
            ..Finding::default()
        };
    }
    let mut f = Finding::default();
    let (mut h, host_inset, host_extent) = mount_movable(case.build);
    if let Err(error) = crate::style_support::new_fixture_support::prepare(
        &mut h,
        case.fixture_contract,
        case.type_segment,
    ) {
        f.fixture_failure = Some(error);
        return f;
    }

    let Some(ink) = ink_bbox(&mut h) else {
        f.no_ink = true;
        return f;
    };
    let Some((id, bounds)) = observed_ink_owner(&mut h, ink, case.type_segment) else {
        f.hit_miss = true;
        f.detail = format!(
            "hit_chain at ink centroid {:?}: {:?}",
            bbox_center(ink),
            h.hit_chain(bbox_center(ink))
                .iter()
                .map(|e| e.type_name)
                .collect::<Vec<_>>()
        );
        return f;
    };
    let envelope = match actual_subtree_envelope(&h, id, id) {
        Ok(rect) => rect,
        Err(error) => {
            f.fixture_failure = Some(error);
            return f;
        }
    };
    if !bbox_inside(ink, envelope, AA_SLACK) {
        f.ink_outside = true;
        f.detail = format!("ink {ink:?} vs allocation {bounds:?}, declared envelope {envelope:?}");
    }
    if !actual_interior_ink_hits(&mut h, bounds, case.type_segment, id) {
        f.hit_miss = true;
        f.detail = format!("no independent owner hit inside allocation {bounds:?}");
    }

    // ── resize: the runtime relayouts; the paint must follow ──
    host_extent.set(Size {
        width: BIG.width - INSET * 2.0,
        height: BIG.height - INSET * 2.0,
    });
    h.resize(BIG);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let Some(ink2) = ink_bbox(&mut h) else {
        f.stale_after_resize = true;
        f.detail = "no ink after resize".to_string();
        return f;
    };
    let Some(bounds2) = h.widget_bounds(id) else {
        f.fixture_failure = Some("observed owner disappeared after resize".into());
        return f;
    };
    let envelope2 = match actual_subtree_envelope(&h, id, id) {
        Ok(rect) => rect,
        Err(error) => {
            f.fixture_failure = Some(error);
            return f;
        }
    };
    let same_bounds = (bounds2.origin.x - bounds.origin.x).abs() < 0.5
        && (bounds2.origin.y - bounds.origin.y).abs() < 0.5
        && (bounds2.size.width - bounds.size.width).abs() < 0.5
        && (bounds2.size.height - bounds.size.height).abs() < 0.5;
    if !bbox_inside(ink2, envelope2, AA_SLACK)
        || (!host_moves_owner(case.fixture_contract) && !same_bounds && ink2 == ink)
    {
        f.stale_after_resize = true;
        f.detail = format!(
            "before: ink {ink:?} bounds {bounds:?}; after resize: ink {ink2:?} bounds {bounds2:?}"
        );
    }
    if !actual_interior_ink_hits(&mut h, bounds2, case.type_segment, id) {
        f.hit_miss = true;
        f.detail = format!(
            "after resize, hit_chain at {:?} lost the widget",
            bbox_center(ink2)
        );
    }
    if host_moves_owner(case.fixture_contract) {
        const SHIFT: u32 = 24;
        host_inset.set(INSET + SHIFT as f32);
        // Increase the receiving window by the same amount as the leading
        // spacers: available owner extent stays fixed while its origin moves.
        h.resize(Size {
            width: BIG.width + SHIFT as f32,
            height: BIG.height + SHIFT as f32,
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let Some(moved) = h.widget_bounds(id) else {
            f.fixture_failure = Some("owner retired during forced displacement".into());
            return f;
        };
        let Some(moved_ink) = ink_bbox(&mut h) else {
            f.no_ink = true;
            return f;
        };
        let expected = Rect::new(
            bounds2.origin.x + SHIFT as f32,
            bounds2.origin.y + SHIFT as f32,
            bounds2.size.width,
            bounds2.size.height,
        );
        if moved != expected {
            f.fixture_failure=Some(format!("forced displacement did not preserve extent and move the actual allocation: {bounds2:?} -> {moved:?}; expected {expected:?}"));
            return f;
        }
        let moved_envelope = match actual_subtree_envelope(&h, id, id) {
            Ok(rect) => rect,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        // Compare only pixels visible in BOTH frames. Previously clipped
        // shadow ink may legitimately appear in the newly exposed strips;
        // every such pixel still faces the full declared-envelope check.
        let common = (
            SHIFT,
            SHIFT,
            BIG.width as u32 + SHIFT,
            BIG.height as u32 + SHIFT,
        );
        let moved_common = ink_bbox_in(&mut h, common);
        if moved_common.map(|ink| translated_ink(ink2, ink, SHIFT, SHIFT)) != Some(true)
            || !bbox_inside(moved_ink, moved_envelope, AA_SLACK)
        {
            f.stale_after_resize = true;
            f.detail=format!("forced displacement: allocation {bounds2:?} -> {moved:?}; ink {ink2:?} -> {moved_ink:?}");
        }
        if !actual_interior_ink_hits(&mut h, moved, case.type_segment, id) {
            f.hit_miss = true;
            f.detail = format!("forced displacement lost interior hit at {moved:?}");
        }
    }
    f
}

fn probe_all() -> Vec<(&'static str, Finding)> {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        roster().iter().map(|c| (c.name, probe(c))).collect()
    })
}

fn print_report(all: &[(&str, Finding)]) {
    eprintln!("\n── geometry ⇄ paint ⇄ hit-test coherence ──");
    for (name, f) in all {
        eprintln!(
            "{name:<18} {}{}{}{}{}",
            if f.no_ink { "NO-INK " } else { "" },
            if f.hit_miss { "HIT-MISS " } else { "" },
            if f.ink_outside {
                "INK-OUTSIDE-DECLARED-ENVELOPE "
            } else {
                ""
            },
            if f.stale_after_resize {
                "STALE-AFTER-RESIZE "
            } else {
                ""
            },
            if let Some(error) = &f.fixture_failure {
                format!("FIXTURE: {error}")
            } else if f.detail.is_empty() {
                "ok".to_string()
            } else {
                f.detail.clone()
            }
        );
    }
    eprintln!();
}

// ─────────────────────────────────────────────────────────────────────────────
// THE VERDICT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn ink_bounds_and_hit_test_agree_before_and_after_resize() {
    let all = probe_all();
    crate::style_support::census::assert_observed("geometry", all.iter().map(|(name, _)| *name));
    print_report(&all);
    let mut offenders: Vec<String> = Vec::new();
    for (name, f) in &all {
        if let Some(error) = &f.fixture_failure {
            offenders.push(format!(
                "{name}: fixture opening/observation failed: {error}"
            ));
        }
        if f.no_ink {
            offenders.push(format!(
                "{name}: painted NO ink at rest inside a hug row/column at a {}×{} \
                 window — its intrinsic size collapsed to nothing, so neither its \
                 bounds nor its hit-test could be checked",
                WIN.width, WIN.height
            ));
        }
        if f.hit_miss {
            offenders.push(format!(
                "{name}: real allocation-interior ink does not hit \
                 the widget — {}",
                f.detail
            ));
        }
        if f.ink_outside {
            offenders.push(format!(
                "{name}: painted ink lies OUTSIDE its declared paint envelope (more than the \
                 {AA_SLACK} px anti-alias slack) — {}",
                f.detail
            ));
        }
        if f.stale_after_resize {
            offenders.push(format!(
                "{name}: after `resize({}×{} → {}×{})` the ink no longer agrees with \
                 the relaid-out bounds (stale prepared geometry, or ink outside the \
                 new bounds) — {}",
                WIN.width, WIN.height, BIG.width, BIG.height, f.detail
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} geometry ⇄ paint ⇄ hit-test disagreement(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: the probe sees a widget move. A `Button` mounted at
/// the inset must report bounds at ≥ INSET on both axes and its ink there —
/// a probe that read the pre-layout origin would place both at (0, 0).
#[test]
fn probe_reads_laid_out_bounds_not_the_origin() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut h = mount(|| Box::new(button("OK")));
        let ink = ink_bbox(&mut h).expect("a Button paints ink");
        let names: Vec<&str> = h
            .hit_chain(bbox_center(ink))
            .iter()
            .map(|e| e.type_name)
            .collect();
        let (_, bounds) = find_target(&h, bbox_center(ink), "Button")
            .unwrap_or_else(|| panic!("hit names the Button; chain = {names:?}"));
        assert!(
            bounds.origin.x >= INSET - 0.5 && bounds.origin.y >= INSET - 0.5,
            "{bounds:?}"
        );
        assert!(
            ink.0 as f32 >= INSET - 1.0 && ink.1 as f32 >= INSET - 1.0,
            "{ink:?}"
        );
        assert!(
            bbox_inside(ink, bounds, AA_SLACK),
            "ink {ink:?} ⊆ bounds {bounds:?}"
        );
    });
}

#[test]
fn mounted_generic_type_identity_is_not_its_last_generic_argument() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut h = mount(|| {
            Box::new(openapp_widgets::code_area(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("hello".to_string()),
            )))
        });
        let ink = ink_bbox(&mut h).expect("nonempty real editor");
        assert!(
            find_target(&h, bbox_center(ink), "CodeArea").is_some(),
            "qualified generic owner must be observed"
        );
        assert!(
            find_target(&h, bbox_center(ink), "String").is_none(),
            "generic argument must not impersonate widget identity"
        );
    });
}

#[test]
fn geometry_envelope_and_displacement_controls_reject_undeclared_or_stale_ink() {
    let allocation = Rect::new(40.0, 40.0, 80.0, 30.0);
    let outside = (32, 40, 120, 70);
    assert!(
        !bbox_inside(outside, allocation, AA_SLACK),
        "undeclared 8px decoration must fail"
    );
    assert!(
        bbox_inside(outside, Rect::new(32.0, 40.0, 88.0, 30.0), AA_SLACK),
        "only the actual declared envelope admits decoration"
    );
    assert!(
        interior_ink_center(outside, allocation).is_some(),
        "decoration cannot replace interior observation"
    );
    assert!(
        interior_ink_center((0, 0, 8, 8), allocation).is_none(),
        "external ink alone cannot count as owner ink"
    );
    assert!(
        !translated_ink(outside, outside, 24, 24),
        "stale geometry must fail even when its old bounds remain in the window"
    );
    assert!(translated_ink(outside, (56, 64, 144, 94), 24, 24));
}

// These fixtures deliberately introduce the exact bugs the generic oracle
// must reject. They execute through normal runtime layout, paint and hit-test.
struct GeometryControl {
    overflow: bool,
    declares: bool,
    stale: bool,
    first: std::cell::Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
}
impl openapp_widget::Renderable for GeometryControl {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let first = self.first.get().unwrap_or(bounds);
        self.first.set(Some(first));
        let rect = if self.stale { first } else { bounds };
        let rect = if self.overflow {
            openapp_geo::space::Rect::new(
                rect.origin.x - 8.0,
                rect.origin.y,
                rect.size.width + 8.0,
                rect.size.height,
            )
        } else {
            rect
        };
        ctx.painter.fill_rect(
            rect,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(150, 20, 60)),
        );
    }
}
impl Widget for GeometryControl {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(80.0))
            .with_height(openapp_style::Dimension::Px(30.0))
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn type_name(&self) -> &'static str {
        "GeometryControl"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn paint_overflow(&self) -> openapp_geo::Insets {
        openapp_geo::Insets {
            left: if self.declares { 8.0 } else { 0.0 },
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        }
    }
}
fn geometry_control(overflow: bool, declares: bool, stale: bool) -> Box<dyn Widget> {
    Box::new(GeometryControl {
        overflow,
        declares,
        stale,
        first: std::cell::Cell::new(None),
    })
}
#[test]
fn runtime_geometry_probe_rejects_undeclared_overflow_and_stale_paint() {
    on_main(|| {
        let case = |build| Case {
            raster_placement: crate::style_support::roster::RasterPlacement::Widget,
            name: "geometry-negative-control",
            type_segment: "GeometryControl",
            fixture_contract: crate::style_support::new_fixture_support::Contract::Mounted,
            nonempty_companion: None,
            build,
        };
        let ordinary = probe(&case(|| geometry_control(false, false, false)));
        assert!(
            ordinary.fixture_failure.is_none()
                && !ordinary.no_ink
                && !ordinary.hit_miss
                && !ordinary.ink_outside
                && !ordinary.stale_after_resize,
            "ordinary control {ordinary:?}"
        );
        let declared = probe(&case(|| geometry_control(true, true, false)));
        assert!(
            declared.fixture_failure.is_none()
                && !declared.no_ink
                && !declared.hit_miss
                && !declared.ink_outside
                && !declared.stale_after_resize,
            "declared decoration control {declared:?}"
        );
        let undeclared = probe(&case(|| geometry_control(true, false, false)));
        assert!(
            undeclared.ink_outside,
            "actual undeclared geometry must fail {undeclared:?}"
        );
        let stale = probe(&case(|| geometry_control(false, false, true)));
        assert!(
            stale.stale_after_resize,
            "actual stale geometry must fail under forced displacement {stale:?}"
        );
    });
}

fn needs_body_isolation(contract: crate::style_support::new_fixture_support::Contract) -> bool {
    use crate::style_support::new_fixture_support::{Contract, Open};
    matches!(
        contract,
        Contract::PopupBody {
            open: Open::Click | Open::InputField | Open::Ellipsis,
            ..
        } | Contract::FindBar
    )
}
fn uniform_clear(rgba: &[u8]) -> bool {
    !rgba.is_empty() && rgba.chunks_exact(4).all(|pixel| pixel == &rgba[..4])
}
fn same_interior_pixels(first: &[u8], second: &[u8], size: (u32, u32), bounds: Rect) -> bool {
    if first.len() != second.len() {
        return false;
    }
    let mut samples = 0;
    for y in (bounds.origin.y + AA_SLACK).max(0.0).ceil() as u32
        ..(bounds.origin.y + bounds.size.height - AA_SLACK)
            .min(size.1 as f32)
            .floor() as u32
    {
        for x in (bounds.origin.x + AA_SLACK).max(0.0).ceil() as u32
            ..(bounds.origin.x + bounds.size.width - AA_SLACK)
                .min(size.0 as f32)
                .floor() as u32
        {
            let i = ((y * size.0 + x) * 4) as usize;
            samples += 1;
            if first[i..i + 4] != second[i..i + 4] {
                return false;
            }
        }
    }
    samples > 0
}
fn observed_body_bounds(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    contract: crate::style_support::new_fixture_support::Contract,
) -> Result<Rect, String> {
    if matches!(
        contract,
        crate::style_support::new_fixture_support::Contract::DetachedTooltip
    ) {
        h.find(openapp_platform::query::Query::label("w408 live tooltip"))
            .unique_ax()
            .and_then(|node| node.bounds)
            .ok_or("live tooltip lost its measured content geometry".into())
    } else {
        h.widget_bounds(id).ok_or("popup body owner retired".into())
    }
}
/// Input transparency is the positive contract of a visual presenter. Its
/// actual owning origin must still receive input; a body hit is a regression.
fn tooltip_does_not_intercept(
    h: &HeadlessHarness<WidgetApp>,
    presenter: WidgetId,
    body: Rect,
) -> Result<(), String> {
    let origins = crate::style_support::new_fixture_support::mounted_matches(h, "Button")?;
    if origins.len() != 1 {
        return Err(format!("tooltip origin must remain unique: {origins:?}"));
    }
    let (origin, rect) = origins[0];
    let center = Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    );
    if !h
        .hit_chain(center)
        .iter()
        .any(|entry| entry.widget == origin)
    {
        return Err("tooltip blocks its actual origin".into());
    }
    let center = Point::new(
        body.origin.x + body.size.width * 0.5,
        body.origin.y + body.size.height * 0.5,
    );
    if h.hit_chain(center)
        .iter()
        .any(|entry| entry.widget == presenter)
    {
        return Err("tooltip presenter incorrectly intercepts input".into());
    }
    Ok(())
}
fn has_actual_interior_ink(h: &mut HeadlessHarness<WidgetApp>, bounds: Rect) -> bool {
    let (w, height) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let bg = &rgba[..3];
    for y in bounds.origin.y.max(0.0).ceil() as u32
        ..(bounds.origin.y + bounds.size.height)
            .min(height as f32)
            .floor() as u32
    {
        for x in bounds.origin.x.max(0.0).ceil() as u32
            ..(bounds.origin.x + bounds.size.width).min(w as f32).floor() as u32
        {
            let i = ((y * w + x) * 4) as usize;
            if &rgba[i..i + 3] != bg {
                return true;
            }
        }
    }
    false
}
/// Isolated popup paint includes its real panel and body, never the opener
/// or an unrelated full-window ancestor. Require exactly one mounted popup
/// subtree containing the source-census body and union only its paint owners.
fn actual_popup_envelope(h: &HeadlessHarness<WidgetApp>, body: WidgetId) -> Result<Rect, String> {
    let runtime = h
        .app()
        .runtime(h.app().primary_window())
        .ok_or("missing receiving runtime")?;
    let roots = runtime
        .mounted_popup_ids()
        .into_iter()
        .filter(|root| *root == body || runtime.descendants(*root).contains(&body))
        .collect::<Vec<_>>();
    if roots.len() != 1 {
        return Err(format!(
            "body {body:?} requires one actual popup root, got {roots:?}"
        ));
    }
    actual_subtree_envelope(h, roots[0], body)
}
/// Each visible component owns its own allocation and decoration. A paint-empty
/// composite does not acquire its children's geometry as its own overflow.
/// Only this actual subtree participates; hidden branches are pruned.
fn actual_subtree_envelope(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    required: WidgetId,
) -> Result<Rect, String> {
    let runtime = h
        .app()
        .runtime(h.app().primary_window())
        .ok_or("missing receiving runtime")?;
    let mut ids = Vec::new();
    {
        let arena = runtime.arena();
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            // Match the runtime's shown-tree traversal: structural hidden
            // children remain registered but deliberately have no solve/paint.
            if arena
                .visibility(id)
                .eq(&openapp_widget::Visibility::HiddenSubtree)
            {
                continue;
            }
            let widget = arena.get(id).ok_or_else(|| {
                format!("popup component {id:?} retired during shown-tree traversal")
            })?;
            ids.push(id);
            let mut children = Vec::new();
            widget.children(&mut children);
            pending.extend(children.into_iter().rev());
        }
    }
    if !ids.contains(&required) {
        return Err(format!(
            "required owner {required:?} is not in its actual shown subtree"
        ));
    }
    let mut envelope: Option<Rect> = None;
    for id in ids {
        let Some(rect) = runtime.native_paint_envelope_for_test(id)? else {
            continue;
        };
        envelope = Some(match envelope {
            None => rect,
            Some(before) => {
                let x = before.origin.x.min(rect.origin.x);
                let y = before.origin.y.min(rect.origin.y);
                Rect::new(
                    x,
                    y,
                    (before.origin.x + before.size.width).max(rect.origin.x + rect.size.width) - x,
                    (before.origin.y + before.size.height).max(rect.origin.y + rect.size.height)
                        - y,
                )
            }
        });
    }
    envelope.ok_or("subtree has no visible measured components".into())
}

/// Explicitly request the normal runtime's complete root repaint before
/// comparing popup composition. This neither changes renderer state nor uses
/// the harness's full-clear fault; coverage is measured from actual damage.
fn capture_complete_root_frame(h: &mut HeadlessHarness<WidgetApp>) -> Result<Vec<u8>, String> {
    let window = h.app().primary_window();
    if !h
        .app()
        .runtime(window)
        .ok_or("missing runtime")?
        .mark_root_paint_dirty_window_scoped()
    {
        return Err("missing root repaint owner".into());
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (width, height) = h.physical_size();
    let damage = h.last_damage_rects();
    if !h.last_frame_was_full_clear() {
        for y in 0..height {
            for x in 0..width {
                let point = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                if !damage.iter().any(|rect| rect.contains(point)) {
                    return Err(format!("requested full root repaint left native pixel {point:?} outside actual damage {damage:?}"));
                }
            }
        }
    }
    Ok(h.framebuffer_rgba())
}
fn probe_isolated_body(case: &Case) -> Finding {
    use crate::style_support::new_fixture_support::{mounted_matches, Contract};
    use openapp_widget::Styled;
    let visible = Signal::new(0.0f32);
    let observed_visibility = visible.clone();
    let build = case.build;
    // A window-rooted glass body reads its original backdrop. Keep its
    // opener outside that backdrop before asserting isolation; overlapping
    // chrome is intentionally part of the material, not body geometry.
    let opener_top =
        if case.raster_placement == crate::style_support::roster::RasterPlacement::Window {
            INSET + 80.0
        } else {
            INSET
        };
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            row().child(OffsetSpacer(Signal::new(INSET), true)).child(
                column()
                    .child(OffsetSpacer(Signal::new(opener_top), false))
                    .child(
                        openapp_widgets::container()
                            .body(build())
                            .opacity(visible.clone()),
                    ),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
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
    let mut f = Finding::default();
    let closed = h.framebuffer_rgba();
    if !uniform_clear(&closed) {
        f.fixture_failure = Some("closed hidden opener was not an isolated clear frame".into());
        return f;
    }
    // Open using the normal, visible interactive producer. Hiding it cannot
    // substitute for proving its real body was installed by user input.
    observed_visibility.set(1.0);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if uniform_clear(&h.framebuffer_rgba()) {
        f.fixture_failure = Some("normal visible opener has no ink".into());
        return f;
    }
    if let Err(error) = crate::style_support::new_fixture_support::prepare(
        &mut h,
        case.fixture_contract,
        case.type_segment,
    ) {
        f.fixture_failure = Some(error);
        return f;
    }
    let owners = match mounted_matches(&h, case.type_segment) {
        Ok(owners) => owners,
        Err(error) => {
            f.fixture_failure = Some(error);
            return f;
        }
    };
    if owners.len() != 1 {
        f.fixture_failure = Some(format!("expected one real popup body, got {owners:?}"));
        return f;
    }
    let id = owners[0].0;
    let mut prior: Option<(Rect, (u32, u32, u32, u32))> = None;
    for size in [WIN, BIG] {
        h.resize(size);
        observed_visibility.set(1.0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let bounds = match observed_body_bounds(&h, id, case.fixture_contract) {
            Ok(bounds) => bounds,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let visible_frame = match capture_complete_root_frame(&mut h) {
            Ok(frame) => frame,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        if matches!(case.fixture_contract, Contract::DetachedTooltip) {
            if let Err(error) = tooltip_does_not_intercept(&h, id, bounds) {
                f.fixture_failure = Some(error);
                return f;
            }
        } else if !actual_interior_ink_hits(&mut h, bounds, case.type_segment, id) {
            f.hit_miss = true;
            f.detail = "normal visible producer's real body lacks an ink hit".into();
            return f;
        }
        observed_visibility.set(0.0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let isolated_bounds = match observed_body_bounds(&h, id, case.fixture_contract) {
            Ok(bounds) => bounds,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let isolated = match capture_complete_root_frame(&mut h) {
            Ok(frame) => frame,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        if isolated_bounds != bounds
            || !same_interior_pixels(&visible_frame, &isolated, h.physical_size(), bounds)
        {
            f.fixture_failure=Some(format!("opener isolation changed the body geometry or interior pixels: visible {bounds:?}, isolated {isolated_bounds:?}"));
            return f;
        }
        let Some(ink) = ink_bbox(&mut h) else {
            f.no_ink = true;
            return f;
        };
        let envelope_result = if matches!(case.fixture_contract, Contract::DetachedTooltip) {
            let bubble = h
                .find(openapp_platform::query::Query::label("w408 live tooltip"))
                .unique_ax()
                .and_then(|node| node.widget_id())
                .expect("actual tooltip bubble owner");
            declared_envelope(&h, bubble, bounds)
        } else {
            actual_popup_envelope(&h, id)
        };
        let envelope = match envelope_result {
            Ok(envelope) => envelope,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        if !bbox_inside(ink, envelope, AA_SLACK) {
            f.ink_outside = true;
            f.detail=format!("isolated whole-frame body ink {ink:?} exceeds actual declared envelope {envelope:?}");
        }
        if matches!(case.fixture_contract, Contract::DetachedTooltip) {
            if !has_actual_interior_ink(&mut h, bounds) {
                f.no_ink = true;
            }
            if let Err(error) = tooltip_does_not_intercept(&h, id, bounds) {
                f.fixture_failure = Some(error);
                return f;
            }
        } else if !actual_interior_ink_hits(&mut h, bounds, case.type_segment, id) {
            f.hit_miss = true;
            f.detail = "isolated body lost its interior ink hit".into();
        }
        if let Some((previous, previous_ink)) = prior {
            if previous != bounds && previous_ink == ink {
                f.stale_after_resize = true;
                f.detail=format!("popup allocation changed {previous:?} -> {bounds:?} but isolated ink stayed {ink:?}");
            }
        }
        prior = Some((bounds, ink));
    }
    f
}

#[test]
fn popup_isolation_controls_require_real_clear_baseline_and_identical_body_pixels() {
    assert!(uniform_clear(&[1, 2, 3, 255, 1, 2, 3, 255]));
    assert!(
        !uniform_clear(&[1, 2, 3, 255, 2, 2, 3, 255]),
        "one contaminating pixel must invalidate isolation"
    );
    let frame = vec![30u8; 12 * 12 * 4];
    let mut changed = frame.clone();
    changed[(6 * 12 + 6) * 4] = 31;
    let body = Rect::new(1.0, 1.0, 10.0, 10.0);
    assert!(same_interior_pixels(&frame, &frame, (12, 12), body));
    assert!(
        !same_interior_pixels(&frame, &changed, (12, 12), body),
        "a one-channel body mutation from inherited opacity must fail"
    );
    assert!(
        !same_interior_pixels(&frame, &frame, (12, 12), Rect::new(0.0, 0.0, 1.0, 1.0)),
        "zero interior samples cannot pass"
    );
}

#[test]
fn noninterception_control_rejects_actual_interactive_ancestor() {
    on_main(|| {
        let h = mount(|| Box::new(openapp_widgets::container().body(button("origin"))));
        let owners = crate::style_support::new_fixture_support::mounted_matches(&h, "Container")
            .expect("actual container owner");
        assert_eq!(owners.len(), 1);
        let error = tooltip_does_not_intercept(&h, owners[0].0, owners[0].1).expect_err(
            "an interactive ancestor must not masquerade as a nonintercepting presenter",
        );
        assert!(
            error.contains("incorrectly intercepts"),
            "must reach real interception check, not fail fixture setup: {error}"
        );
    });
}

#[test]
fn axis_offset_fixture_has_no_cross_axis_floor() {
    on_main(|| {
        let offset = Signal::new(40.0);
        let horizontal = OffsetSpacer(offset.clone(), true);
        let vertical = OffsetSpacer(offset.clone(), false);
        assert_eq!(
            horizontal.extent(),
            Size {
                width: 40.0,
                height: 0.0
            }
        );
        assert_eq!(
            vertical.extent(),
            Size {
                width: 0.0,
                height: 40.0
            }
        );
        offset.set(64.0);
        assert_eq!(
            horizontal.extent(),
            Size {
                width: 64.0,
                height: 0.0
            }
        );
        assert_eq!(
            vertical.extent(),
            Size {
                width: 0.0,
                height: 64.0
            }
        );
    });
}

#[test]
fn popup_envelope_excludes_unrelated_full_window_root_and_rejects_undeclared_body_overflow() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::container()));
        let mut h = {
            let __w606_mount_app = app;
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
        let window = h.app().primary_window();
        let origin = h.app().runtime(window).unwrap().root().unwrap();
        h.app_mut().runtime_mut(window).unwrap().push_popup(
            openapp_widget::Popup::new(GeometryControl {
                overflow: true,
                declares: false,
                stale: false,
                first: std::cell::Cell::new(None),
            })
            .anchor(openapp_widget::PopupAnchor::window_center()),
            openapp_widget::OverlayOrigin::Node(origin),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let owners =
            crate::style_support::new_fixture_support::mounted_matches(&h, "GeometryControl")
                .unwrap();
        assert_eq!(owners.len(), 1);
        let envelope = actual_popup_envelope(&h, owners[0].0).unwrap();
        assert!(
            envelope.size.width < WIN.width && envelope.size.height < WIN.height,
            "unrelated full-window root must not enlarge popup envelope {envelope:?}"
        );
        let ink = ink_bbox(&mut h).expect("actual sabotaged popup ink");
        assert!(!bbox_inside(ink,envelope,AA_SLACK),"undeclared body overflow must fail despite full-window ancestor: {ink:?} vs {envelope:?}");
    });
}

#[test]
fn full_root_reference_repaint_covers_real_viewport_and_is_stable() {
    on_main(|| {
        let mut h = mount(|| Box::new(button("full repaint reference")));
        let first = capture_complete_root_frame(&mut h).expect("real full frame");
        let second = capture_complete_root_frame(&mut h).expect("second real full frame");
        assert!(
            first == second,
            "stationary full-frame reference must be exactly stable"
        );
    });
}

struct RestoreOverlayMotion(openapp_style::AccessibilityPreferences);
impl Drop for RestoreOverlayMotion {
    fn drop(&mut self) {
        openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
    }
}
fn stable_overlay_motion() -> RestoreOverlayMotion {
    let signal = openapp_style::AccessibilityPreferences::signal();
    let prior = signal.peek();
    let mut stable = prior;
    stable.reduce_motion = true;
    openapp_style::AccessibilityPreferences::set_system_for_test(stable);
    RestoreOverlayMotion(prior)
}
fn frame_delta_bbox(closed: &[u8], open: &[u8], width: u32) -> Option<(u32, u32, u32, u32)> {
    assert_eq!(closed.len(), open.len());
    assert!(width > 0);
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for (index, (before, after)) in closed.chunks_exact(4).zip(open.chunks_exact(4)).enumerate() {
        if before != after {
            let x = index as u32 % width;
            let y = index as u32 / width;
            bbox = Some(match bbox {
                None => (x, y, x + 1, y + 1),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
            });
        }
    }
    bbox
}
/// Noninteractive overlays may alpha-compose with their real visible origin.
/// Their contract is a paired closed/open delta over a stable underlay, not an
/// assertion that hiding the origin preserves alpha-composited interior bytes.
fn probe_noninteractive_overlay(case: &Case) -> Finding {
    let _motion = stable_overlay_motion();
    let mut f = Finding::default();
    let mut prior: Option<(Rect, (u32, u32, u32, u32))> = None;
    for size in [WIN, BIG] {
        // Each size has an independent real harness and the same constructor,
        // origin, hover and dwell. No state is copied from the other leg.
        let mut h = mount(case.build);
        h.resize(size);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if let Err(error) = crate::style_support::new_fixture_support::begin_tooltip_hover(&mut h) {
            f.fixture_failure = Some(error);
            return f;
        }
        if h.find(openapp_platform::query::Query::label("w408 live tooltip"))
            .unique_ax()
            .is_some()
        {
            f.fixture_failure =
                Some("closed tooltip reference already contains a bubble before dwell".into());
            return f;
        }
        let closed = match capture_complete_root_frame(&mut h) {
            Ok(frame) => frame,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let bounds = match crate::style_support::new_fixture_support::finish_tooltip_dwell(
            &mut h,
            case.type_segment,
        ) {
            Ok(bounds) => bounds,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let open = match capture_complete_root_frame(&mut h) {
            Ok(frame) => frame,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let presenters =
            match crate::style_support::new_fixture_support::mounted_matches(&h, case.type_segment)
            {
                Ok(ids) => ids,
                Err(error) => {
                    f.fixture_failure = Some(error);
                    return f;
                }
            };
        if presenters.len() != 1 {
            f.fixture_failure = Some(format!("one actual presenter required: {presenters:?}"));
            return f;
        }
        let Some(bubble) = h
            .find(openapp_platform::query::Query::label("w408 live tooltip"))
            .unique_ax()
            .and_then(|node| node.widget_id())
        else {
            f.fixture_failure = Some("bubble AX geometry lacks its actual mounted owner".into());
            return f;
        };
        let envelope = match declared_envelope(&h, bubble, bounds) {
            Ok(rect) => rect,
            Err(error) => {
                f.fixture_failure = Some(error);
                return f;
            }
        };
        let (width, _) = h.physical_size();
        let Some(delta) = frame_delta_bbox(&closed, &open, width) else {
            f.no_ink = true;
            f.detail = "dwell produced no actual painted bubble delta".into();
            return f;
        };
        if !bbox_inside(delta, envelope, AA_SLACK) {
            f.ink_outside = true;
            f.detail=format!("noninteractive overlay changed pixels outside actual bubble declaration: delta {delta:?}, bubble {bounds:?}, envelope {envelope:?}");
        }
        let mut inside_changed = false;
        for (index, (a, b)) in closed.chunks_exact(4).zip(open.chunks_exact(4)).enumerate() {
            let point = Point::new(
                (index as u32 % width) as f32 + 0.5,
                (index as u32 / width) as f32 + 0.5,
            );
            if a != b && bounds.contains(point) {
                inside_changed = true;
                break;
            }
        }
        if !inside_changed {
            f.no_ink = true;
            f.detail = "bubble has no changed interior pixel".into();
        }
        for owner in [presenters[0].0, bubble] {
            if let Err(error) = tooltip_does_not_intercept(&h, owner, bounds) {
                f.fixture_failure = Some(error);
                return f;
            }
        }
        if let Some((before, ink)) = prior {
            if before != bounds && ink == delta {
                f.stale_after_resize = true;
                f.detail = format!(
                    "resized bubble {before:?} -> {bounds:?} retained unchanged delta {delta:?}"
                );
            }
        }
        prior = Some((bounds, delta));
    }
    f
}
#[test]
fn paired_overlay_reference_rejects_missing_artwork_and_extra_outside_ink() {
    let closed = vec![255u8; 12 * 12 * 4];
    assert!(
        frame_delta_bbox(&closed, &closed, 12).is_none(),
        "missing bubble cannot pass"
    );
    let mut open = closed.clone();
    open[(5 * 12 + 5) * 4] = 0;
    let body = Rect::new(4.0, 4.0, 4.0, 4.0);
    assert!(bbox_inside(
        frame_delta_bbox(&closed, &open, 12).unwrap(),
        body,
        AA_SLACK
    ));
    open[0] = 0;
    assert!(
        !bbox_inside(
            frame_delta_bbox(&closed, &open, 12).unwrap(),
            body,
            AA_SLACK
        ),
        "one unexplained outside pixel invalidates the overlay reference"
    );
}

#[test]
fn geometry_fixture_extent_changes_without_replacing_its_child_owner() {
    on_main(|| {
        let (mut h, offset, extent) =
            mount_movable(|| Box::new(openapp_widget::Sizable::fill(openapp_widgets::container())));
        let owners =
            crate::style_support::new_fixture_support::mounted_matches(&h, "Container").unwrap();
        assert_eq!(owners.len(), 1);
        let (id, before) = owners[0];
        assert!(before.size.width > 0.0 && before.size.height > 0.0);
        extent.set(Size {
            width: 180.0,
            height: 120.0,
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let resized = h
            .widget_bounds(id)
            .expect("same child owner after fixture extent write");
        assert_ne!(before.size, resized.size);
        offset.set(INSET + 24.0);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let moved = h.widget_bounds(id).unwrap();
        assert_eq!(moved.size, resized.size);
        assert_eq!(moved.origin.x, resized.origin.x + 24.0);
        assert_eq!(moved.origin.y, resized.origin.y + 24.0);
    });
}

#[test]
fn find_bar_envelope_requires_search_geometry_and_admits_replace_only_after_real_reveal() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let case = roster()
            .into_iter()
            .find(|case| {
                matches!(
                    case.fixture_contract,
                    crate::style_support::new_fixture_support::Contract::FindBar
                )
            })
            .expect("canonical FindBar fixture");
        let mut h = mount(case.build);
        crate::style_support::new_fixture_support::prepare(
            &mut h,
            case.fixture_contract,
            case.type_segment,
        )
        .expect("actual find controller opens");
        let owners =
            crate::style_support::new_fixture_support::mounted_matches(&h, "FindBar").unwrap();
        assert_eq!(owners.len(), 1);
        let body = owners[0].0;
        let window = h.app().primary_window();
        let (search, replace) = {
            let runtime = h.app().runtime(window).unwrap();
            let arena = runtime.arena();
            let mut fields = Vec::new();
            arena.get(body).unwrap().children(&mut fields);
            assert_eq!(
                fields.len(),
                2,
                "production FindBar registers search and replace field owners"
            );
            assert!(
                !arena
                    .visibility(fields[0])
                    .eq(&openapp_widget::Visibility::HiddenSubtree),
                "search field must be shown now"
            );
            assert!(
                arena
                    .visibility(fields[1])
                    .eq(&openapp_widget::Visibility::HiddenSubtree),
                "replace field must be structurally hidden in find mode"
            );
            assert!(
                runtime.bounds_for_test_support().get(fields[0]).is_some(),
                "shown search requires actual solve"
            );
            (fields[0], fields[1])
        };
        assert!(
            h.widget_bounds(search).is_some(),
            "shown search must have native geometry"
        );
        assert!(
            h.app()
                .runtime(window)
                .unwrap()
                .native_paint_envelope_for_test(replace)
                .unwrap()
                .is_none(),
            "hidden replace contributes no native paint allocation"
        );
        actual_popup_envelope(&h, body)
            .expect("hidden replace must not erase the real shown popup envelope");
        let handle = openapp_platform::window::empty_window_handle_for_test_support(window);
        handle.find_bar().show_replace();
        let _ = h.dispatch_event(&openapp_platform::UiEvent::FocusGained);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let runtime = h.app().runtime(window).unwrap();
            let arena = runtime.arena();
            assert!(
                !arena
                    .visibility(replace)
                    .eq(&openapp_widget::Visibility::HiddenSubtree),
                "actual replace command must reveal the same field owner"
            );
            assert!(
                runtime.bounds_for_test_support().get(replace).is_some(),
                "newly shown replace requires actual solve"
            );
        }
        let rect = h
            .widget_bounds(replace)
            .expect("revealed replace requires native geometry");
        assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
        actual_popup_envelope(&h, replace)
            .expect("same revealed owner must now participate in popup envelope");
    });
}

// A real paint-empty composite with one actual child tests subtree ownership.
// The child, not its parent, declares the eight-pixel decoration.
struct EnvelopeComposite {
    inner: openapp_widgets::Container,
    clip: bool,
}
impl openapp_widget::Renderable for EnvelopeComposite {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EnvelopeComposite {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "EnvelopeComposite"
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.inner.register_children(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.inner.children(out);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(80.0))
            .with_height(openapp_style::Dimension::Px(30.0))
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        if self.clip {
            openapp_widget::Mapping::new().clip(openapp_widget::MappingValue::computed(|bounds| {
                Some(openapp_widget::ChildClip::square(bounds))
            }))
        } else {
            openapp_widget::Mapping::new()
        }
    }
}
fn envelope_composite(declares: bool, clip: bool) -> Box<dyn Widget> {
    Box::new(EnvelopeComposite {
        inner: openapp_widgets::container().body(geometry_control(true, declares, false)),
        clip,
    })
}
#[test]
fn actual_subtree_envelope_preserves_child_declarations_clips_and_rejects_sabotage() {
    on_main(|| {
        for (build, declared, clipped) in [
            (
                (|| envelope_composite(true, false)) as fn() -> Box<dyn Widget>,
                true,
                false,
            ),
            (
                (|| envelope_composite(false, false)) as fn() -> Box<dyn Widget>,
                false,
                false,
            ),
            (
                (|| envelope_composite(true, true)) as fn() -> Box<dyn Widget>,
                true,
                true,
            ),
        ] {
            let mut h = mount(build);
            let owners =
                crate::style_support::new_fixture_support::mounted_matches(&h, "EnvelopeComposite")
                    .unwrap();
            assert_eq!(owners.len(), 1);
            let (id, bounds) = owners[0];
            assert_eq!(bounds, Rect::new(40.0, 40.0, 80.0, 30.0));
            let envelope = actual_subtree_envelope(&h, id, id).unwrap();
            let ink = ink_bbox(&mut h).expect("real child paint");
            let expected = if declared && !clipped {
                Rect::new(32.0, 40.0, 88.0, 30.0)
            } else {
                bounds
            };
            assert_eq!(
                envelope, expected,
                "clip must apply after child decoration expansion"
            );
            assert_eq!(
                ink,
                if clipped {
                    (40, 40, 120, 70)
                } else {
                    (32, 40, 120, 70)
                },
                "actual native clip and child paint"
            );
            assert_eq!(
                bbox_inside(ink, envelope, AA_SLACK),
                declared,
                "undeclared child overflow still fails"
            );
            assert!(
                envelope.size.width < WIN.width,
                "unrelated ancestors do not enlarge the envelope"
            );
        }
    });
}

// w6-01b work aperture: first hover is real, reported setup. The measured
// move stays in the same already-hovered recipient chain; no style/layout
// mutation is smuggled into the zero-repreparation claim.
fn geometry_work_delta(
    before: &openapp_widget::geometry_discovery_probe::DerivedCounts,
    after: &openapp_widget::geometry_discovery_probe::DerivedCounts,
    limit: u64,
) -> Result<(), String> {
    if before.keys().ne(after.keys()) {
        return Err(format!(
            "geometry bindings changed during stable input: {before:?} -> {after:?}"
        ));
    }
    for (owner, count) in after {
        let delta = count
            .checked_sub(before[owner])
            .ok_or("geometry evaluation counter moved backwards")?;
        if delta > limit {
            return Err(format!(
                "owner {owner:?} evaluated geometry {delta} times (limit {limit})"
            ));
        }
    }
    Ok(())
}
fn stable_geometry_pointer_pair(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bounds: Rect,
) -> Option<(Point, Point)> {
    for yi in 1..16 {
        for xi in 1..16 {
            let first = Point::new(
                bounds.origin.x + bounds.size.width * xi as f32 / 16.0,
                bounds.origin.y + bounds.size.height * yi as f32 / 16.0,
            );
            let next = Point::new(first.x + 0.125, first.y);
            if !bounds.contains(next) {
                continue;
            }
            let chain = h
                .hit_chain(first)
                .into_iter()
                .map(|entry| entry.widget)
                .collect::<Vec<_>>();
            if !chain.contains(&id) {
                continue;
            }
            let next_chain = h
                .hit_chain(next)
                .into_iter()
                .map(|entry| entry.widget)
                .collect::<Vec<_>>();
            if chain == next_chain {
                return Some((first, next));
            }
        }
    }
    None
}
fn observe_geometry_work(
    case: &Case,
    build: fn() -> Box<dyn Widget>,
    static_only: bool,
) -> Result<(), String> {
    use openapp_platform::Modifiers;
    use openapp_widget::geometry_discovery_probe::{self as probe, Mode};
    let mut h = mount(build);
    if !static_only {
        crate::style_support::new_fixture_support::prepare(
            &mut h,
            case.fixture_contract,
            case.type_segment,
        )?;
    }
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if !static_only {
        let owners =
            crate::style_support::new_fixture_support::mounted_matches(&h, case.type_segment)?;
        if owners.is_empty() {
            return Err("fixture has no actual geometry owner".into());
        }
        let mut moves = 0;
        for (id, bounds) in owners {
            let Some((first, next)) = stable_geometry_pointer_pair(&h, id, bounds) else {
                return Err(format!(
                    "no stable actual pointer path through {id:?} {bounds:?}"
                ));
            };
            let (_, hover) = probe::capture(Mode::Counts, || {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: first,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            });
            eprintln!(
                "w601b first-hover {} owner={id:?}: {:?}",
                case.name, hover.work
            );
            let chain = h
                .hit_chain(first)
                .into_iter()
                .map(|entry| entry.widget)
                .collect::<Vec<_>>();
            let next_chain = h
                .hit_chain(next)
                .into_iter()
                .map(|entry| entry.widget)
                .collect::<Vec<_>>();
            if !chain.contains(&id) || chain != next_chain {
                return Err("hover changed the measured recipient path".into());
            }
            let before = probe::derived_counts();
            let (_, work) = probe::capture(Mode::Counts, || {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: next,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick();
            });
            if work.work.preparations != 0 {
                return Err(format!(
                    "stable pointer move re-prepared {} widgets: {:?}",
                    work.work.preparations, work.work
                ));
            }
            geometry_work_delta(&before, &probe::derived_counts(), 1)?;
            moves += 1;
        }
        if moves == 0 {
            return Err("no pointer move measured".into());
        }
    }
    let before = probe::derived_counts();
    h.tick();
    geometry_work_delta(&before, &probe::derived_counts(), 0)?;
    eprintln!(
        "w601b work {} static_only={static_only} mounted_geometry_owners={}",
        case.name,
        before.len()
    );
    Ok(())
}
#[test]
fn full_census_stable_pointer_and_idle_geometry_work() {
    on_main(|| {
        use crate::style_support::new_fixture_support::Contract;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let cases = roster();
        let mut failures = Vec::new();
        let mut observed = Vec::new();
        for case in &cases {
            let static_only = matches!(
                case.fixture_contract,
                Contract::StructuralSpace
                    | Contract::Nonvisual
                    | Contract::EmptyStructure
                    | Contract::DetachedTooltip
            );
            // Tooltips are deliberately input-transparent, so their real opening
            // protocol must still execute before the idle-only observation.
            let result = if matches!(case.fixture_contract, Contract::DetachedTooltip) {
                let mut h = mount(case.build);
                crate::style_support::new_fixture_support::prepare(
                    &mut h,
                    case.fixture_contract,
                    case.type_segment,
                )
                .and_then(|_| {
                    {
                        let __w606_frame_count: u64 = 4;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let before = openapp_widget::geometry_discovery_probe::derived_counts();
                    h.tick();
                    geometry_work_delta(
                        &before,
                        &openapp_widget::geometry_discovery_probe::derived_counts(),
                        0,
                    )
                })
            } else {
                observe_geometry_work(case, case.build, static_only)
            };
            if let Err(error) = result {
                failures.push(format!("{}: {error}", case.name));
            }
            if matches!(case.fixture_contract, Contract::EmptyStructure) {
                match case.nonempty_companion {
                    Some(build) => {
                        let populated = Case {
                            raster_placement: case.raster_placement,
                            name: case.name,
                            type_segment: case.type_segment,
                            fixture_contract: Contract::Mounted,
                            nonempty_companion: None,
                            build,
                        };
                        if let Err(error) = observe_geometry_work(&populated, build, false) {
                            failures.push(format!("{} populated: {error}", case.name));
                        }
                    }
                    None => failures.push(format!("{}: missing populated companion", case.name)),
                }
            }
            observed.push(case.name);
        }
        crate::style_support::census::assert_observed("w601b-pointer-work", observed);
        assert!(
            failures.is_empty(),
            "w601b pointer/idle work findings ({}):\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}
