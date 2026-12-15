//! **focus-outline — every focusable control shows a focus visual.**
//!
//! Keyboard users find their place by the focus indicator. For every roster
//! widget the arm drives REAL keyboard input (the case's declared
//! [`KeyboardEntry`] from a fresh mount, no pointer event, so the runtime is in
//! keyboard modality) and checks four lanes (card `w3-19`):
//!
//! - **A — reachable.** A mount is FOCUS-BEARING when it publishes an AX node
//!   of a focusable role (`openapp_a11y::role_is_focusable`, the AT's view of
//!   what can take focus) or has a Tab stop. A focus-bearing case must be
//!   located, and its declared entry must land focus INSIDE it. It is never
//!   skipped: an unreachable case is named. The converse: every Tab stop
//!   publishes a focusable role (itself or its items), so AT can identify
//!   what the keyboard reaches.
//! - **R — the one ring.** Keyboard focus paints THE theme ring. Its pixels are
//!   MEASURED, not guessed: those that move when `theme.focus_ring.offset`
//!   moves. A private focus visual that ignores the token is not the ring.
//! - **K — the ring is keyboard-only.** A CLICK-focused frame keeps at most a
//!   sliver of the ring. The TEXT FAMILY rings on any focus by design (variant
//!   D) and is not asked. Membership is DERIVED from source: the widget's type
//!   lives in a file that reads the text pack (`defaults::text_field_slots` /
//!   `text_family_focus`) or declares `FocusRingOn::AnyFocus`.
//! - **T — the tint follows any focus.** What keyboard focus changes OUTSIDE
//!   the ring (a collection's active-selection tint) is the native any-focus
//!   look: a frame focused by a click ON that tint (the selected row, so the
//!   click does not move the selection) keeps most of it. A keyboard-only
//!   visual outside the ring is a private ring.
//!
//! **Composed focus (card `w5-74`)** — one keyboard focus, one ring, painted
//! by the focus HOLDER:
//!
//! - (a) a host whose keyboard position is an ITEM (a collection's row, a
//!   sheet's cell) holds the focus itself: it paints the theme ring,
//!   keyboard-only, inside its own box, and shows the position with its
//!   any-focus active item / tint;
//! - (b) content a host paints DETACHED (a cell template) owns no node, so it
//!   holds no focus: it reads none of the host's interaction states (focus,
//!   focus inside, hover, press) as its own — they reach it only through the
//!   host's declared channels (the row ink); DISABLED, inherited, still does;
//! - (c) a child with its own node that holds focus paints its own ring; its
//!   host then shows at most the any-focus tint, never a second ring.
//!
//! The lanes observe that rule: lane A reads the AT's view (a grid's cells
//! included — `ax_hits` enumerates them), lane R the one ring, lane T that
//! nothing outside the ring is keyboard-only — a detached child's ring is such
//! a visual.
//!
//! RED before focus-outline: Button / ToggleButton / MenuButton / SplitButton
//! shipped an EMPTY focus slot — `Tab` onto them painted nothing. RED before
//! w3-19: the arm SKIPPED every case `Tab` did not reach (Combobox / FontPicker
//! until family 3, Chip, Breadcrumb, VirtualList, Menu, SelectableRow,
//! AboutDialog), and counted a collection's selection tint as its ring.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, WidgetId};
use openapp_platform::app::AxTarget;
use openapp_platform::event::{Key, MouseButton};
use openapp_platform::headless::HeadlessHarness;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widget::WidgetInternals;

use std::collections::BTreeSet;

use crate::common::on_main;
use crate::style_support::overlay::{center, locate, mount, region, short, Shot, HALO};
use crate::style_support::roster::{roster, Case, FocusAtOpen, KeyboardEntry};

/// How far lane R moves the theme ring to find its pixels.
const RING_NUDGE: f32 = 2.0;

/// Lane T ignores a loss this small: the anti-aliased fringe where the ring
/// meets the control's own ink does not move with the ring.
const SLIVER: usize = 8;

fn observed_type(case: &Case) -> &'static str {
    use crate::style_support::new_fixture_support::Contract;
    match case.fixture_contract {
        Contract::PopupBody { observed, .. } | Contract::Presented { observed } => observed,
        _ => case.type_name,
    }
}
fn mount_case(theme: &Theme, case: &Case) -> Result<HeadlessHarness<WidgetApp>, String> {
    let mut h = mount(theme, case.build);
    // The same public opening protocol serves every census lane.
    crate::style_support::new_fixture_support::prepare(
        &mut h,
        case.fixture_contract,
        observed_type(case),
    )?;
    let window = crate::style_support::overlay::WIN;
    assert_eq!(
        h.physical_size(),
        (window.width as u32, window.height as u32),
        "pixel oracle uses the real1x fixture window"
    );
    Ok(h)
}
fn case_owner(
    h: &HeadlessHarness<WidgetApp>,
    case: &Case,
) -> Result<Option<(WidgetId, Rect)>, String> {
    use crate::style_support::new_fixture_support::{mounted_matches, Contract};
    let candidates = mounted_matches(h, observed_type(case))?;
    let candidates = if matches!(
        case.fixture_contract,
        Contract::PopupBody { .. }
            | Contract::Presented { .. }
            | Contract::FindBar
            | Contract::DetachedTooltip
    ) {
        candidates
    } else {
        let rt = h
            .app()
            .runtime(h.app().primary_window())
            .ok_or("missing runtime")?;
        let arena = rt.arena();
        let mut root = rt.root().ok_or("missing fixture root")?;
        // Follow the actual shared overlay::mount construction, not type-name
        // uniqueness over wrappers which intentionally use the same widgets.
        for (kind, index) in [("Column", 1), ("Row", 1), ("Container", 0), ("Column", 0)] {
            let widget = arena.get(root).ok_or("missing fixture ancestor")?;
            assert_eq!(
                short(widget.type_name()),
                kind,
                "shared fixture construction changed"
            );
            let mut children = Vec::new();
            widget.children(&mut children);
            root = *children
                .get(index)
                .ok_or("missing constructed fixture child")?;
        }
        if let Some(found) = candidates.iter().find(|(id, _)| *id == root) {
            vec![*found]
        } else {
            let mut ids = vec![root];
            let mut next = 0;
            while next < ids.len() {
                let id = ids[next];
                next += 1;
                arena
                    .get(id)
                    .ok_or("missing case child")?
                    .children(&mut ids);
            }
            candidates
                .into_iter()
                .filter(|(id, _)| ids.contains(id))
                .collect()
        }
    };
    match candidates.as_slice() {
        [] => Ok(None),
        [single] => Ok(Some(*single)),
        _ => Err(format!(
            "{}: ambiguous actual case owners {candidates:?}",
            case.name
        )),
    }
}

/// An explicitly opted-in popup body delegates editing focus to its actual anchor.
/// Prove the registered popup/anchor relation; mere fixture-wide focus is not
/// authority. Other bodies retain their observed scope without inference.
fn delegated_focus_owner(
    h: &HeadlessHarness<WidgetApp>,
    case: &Case,
) -> Result<Option<(WidgetId, Rect)>, String> {
    use crate::style_support::new_fixture_support::{mounted_matches, Contract};
    use crate::style_support::roster::FocusScope;
    if case.focus_scope == FocusScope::Observed {
        return Ok(None);
    }
    let Contract::PopupBody { trigger, .. } = case.fixture_contract else {
        return Err("AnchoredEditingTrigger requires a declared PopupBody contract".into());
    };
    let (body, body_bounds) = case_owner(h, case)?.ok_or("missing popup body")?;
    if focus_inside(h, body) {
        return Err("declared editing delegation instead focused inside the body".into());
    }
    let runtime = h
        .app()
        .runtime(h.app().primary_window())
        .ok_or("missing runtime")?;
    let arena = runtime.arena();
    if arena.get(body).ok_or("missing body")?.is_focusable() {
        return Err("declared editing delegation requires a nonfocusable body".into());
    }
    if body_bounds.size.width <= 0.0 || body_bounds.size.height <= 0.0 {
        return Err("delegated popup body is empty".into());
    }
    let triggers = mounted_matches(h, trigger)?;
    let [(owner, bounds)] = triggers.as_slice() else {
        return Err(format!("ambiguous popup trigger {triggers:?}"));
    };
    let mut matched = 0;
    for root in runtime.mounted_popup_ids() {
        let mut ids = vec![root];
        let mut next = 0;
        while next < ids.len() {
            let id = ids[next];
            next += 1;
            arena
                .get(id)
                .ok_or("missing popup child")?
                .children(&mut ids);
        }
        if ids.contains(&body) {
            let anchor = arena
                .get(root)
                .unwrap()
                .popup_anchor_target_for_overlay_paint();
            if anchor != Some(*owner) {
                return Err(format!(
                    "popup anchor {anchor:?} differs from declared trigger {owner:?}"
                ));
            }
            matched += 1;
        }
    }
    if matched != 1 {
        return Err(format!(
            "body must belong to exactly one anchored popup, found{matched}"
        ));
    }
    if !focus_inside(h, *owner) {
        return Err("actual editing holder is not inside the declared trigger".into());
    }
    let editing = h
        .focused_widget()
        .ok_or("delegated editing holder is absent")?;
    if arena.caret_view_for(editing, |_| ()).is_none() {
        return Err("declared editing delegation has no live registered editing caret".into());
    }
    Ok(Some((*owner, *bounds)))
}
fn focus_owner(
    h: &HeadlessHarness<WidgetApp>,
    case: &Case,
) -> Result<Option<(WidgetId, Rect)>, String> {
    Ok(delegated_focus_owner(h, case)?.or(case_owner(h, case)?))
}
fn verify_delegated_row_navigation(h: &mut HeadlessHarness<WidgetApp>, case: &Case) {
    if delegated_focus_owner(h, case).unwrap().is_none() {
        return;
    }
    let (body, bounds) = case_owner(h, case).unwrap().unwrap();
    let holder = h.focused_widget().expect("delegated editing holder");
    let selected = |h: &HeadlessHarness<WidgetApp>| {
        h.ax_hits()
            .into_iter()
            .filter(|hit| match hit.target {
                AxTarget::Widget(id) => id == body,
                AxTarget::Item { owner, .. } => owner == body,
            })
            .map(|hit| {
                (
                    hit.node.name.clone(),
                    hit.node.value.clone(),
                    hit.node.state.selected,
                )
            })
            .collect::<Vec<_>>()
    };
    let before = selected(h);
    let before_pixels = Shot::take(h);
    h.press_key(Key::ArrowDown);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        h.focused_widget(),
        Some(holder),
        "list navigation must retain the actual delegated editing holder"
    );
    assert!(
        delegated_focus_owner(h, case).unwrap().is_some(),
        "popup/anchor relation must remain live"
    );
    let after = selected(h);
    assert_delegated_row_publication(&before, &after, after.iter().any(|row| row.2));
    assert_eq!(
        case_owner(h, case).unwrap().unwrap().1,
        bounds,
        "row navigation must retain popup allocation"
    );
    let after_pixels = Shot::take(h);
    assert!(
        region(&after_pixels, Some(bounds), None, 0.0)
            .into_iter()
            .any(|(x, y)| before_pixels.px(x, y) != after_pixels.px(x, y)),
        "public row navigation must change visible ink in the actual popup body"
    );
}

/// Every widget type implemented in a production source file that reads the
/// text pack or declares the any-focus ring — the text family, derived from
/// source.
fn text_family() -> BTreeSet<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("read_dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut family = BTreeSet::new();
    for f in files {
        let src = std::fs::read_to_string(&f).expect("read source");
        if !(src.contains("defaults::text_field_slots(")
            || src.contains("text_family_focus(")
            || src.contains("FocusRingOn::AnyFocus"))
        {
            continue;
        }
        for line in src.lines() {
            if let Some(rest) = line.split(" Widget for ").nth(1) {
                if line.trim_start().starts_with("impl") {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    family.insert(name);
                }
            }
        }
    }
    family
}

/// The short type name of `id`, when it has bounds to hit.
fn type_of(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Option<String> {
    let r = h.widget_bounds(id)?;
    h.hit_chain(center(r))
        .into_iter()
        .find(|e| e.widget == id)
        .map(|e| short(e.type_name).to_string())
}

/// Whether keyboard focus currently sits on `id` or inside its subtree.
fn focus_inside(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    h.focused_widget()
        .is_some_and(|f| h.focus_path(f).contains(&id))
}

/// Drive the case's declared keyboard entry.
fn enter(h: &mut HeadlessHarness<WidgetApp>, entry: KeyboardEntry) {
    let keys: &[Key] = match entry {
        KeyboardEntry::Tab => &[Key::Tab],
        KeyboardEntry::Keys(keys) | KeyboardEntry::Trigger { keys, .. } => keys,
    };
    for k in keys {
        let _ = h.press_key(k.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Whether the mount is focus-bearing, and its Tab stops that publish no
/// focusable AX role.
struct Ax {
    focus_bearing: bool,
    silent_stops: Vec<String>,
}

fn ax(h: &HeadlessHarness<WidgetApp>, owner: Option<WidgetId>) -> Ax {
    let inside = |id| owner.is_some_and(|owner| h.focus_path(id).contains(&owner));
    let focusable: Vec<AxTarget> = h
        .ax_hits()
        .iter()
        .filter(|a| openapp_a11y::role_is_focusable(a.node.role))
        .map(|a| a.target)
        .filter(|target| {
            inside(match *target {
                AxTarget::Widget(id) => id,
                AxTarget::Item { owner, .. } => owner,
            })
        })
        .collect();
    let stops: Vec<_> = h.tab_order().into_iter().filter(|id| inside(*id)).collect();
    // A composite's inner focus holder (NumberField's field) is named by the
    // composite: the stop, an ancestor on its path, or the stop's items.
    let silent_stops = stops
        .iter()
        .filter(|&&id| {
            let path = h.focus_path(id);
            !focusable.iter().any(|t| match *t {
                AxTarget::Widget(w) => path.contains(&w),
                // ItemRows can place the focusable items in a real child owner.
                // Its mounted ancestry, like the widget role above, connects
                // those items to this composite's single keyboard stop.
                AxTarget::Item { owner, .. } => h.focus_path(owner).contains(&id),
            })
        })
        .map(|&id| type_of(h, id).unwrap_or_else(|| format!("{id:?}")))
        .collect();
    Ax {
        focus_bearing: !focusable.is_empty() || !stops.is_empty(),
        silent_stops,
    }
}

/// A focus holder's real child-index route from the observed fixture owner.
/// IDs are deliberately not transported between independent runtime arenas.
#[derive(Debug, PartialEq)]
struct FocusHolder {
    route: Vec<usize>,
    kind: String,
}
fn holder(h: &HeadlessHarness<WidgetApp>, case: &Case) -> FocusHolder {
    fn path(
        arena: &openapp_widget::WidgetArena,
        at: WidgetId,
        wanted: WidgetId,
    ) -> Option<Vec<usize>> {
        if at == wanted {
            return Some(Vec::new());
        }
        let mut children = Vec::new();
        arena.get(at)?.children(&mut children);
        for (index, child) in children.into_iter().enumerate() {
            if let Some(mut tail) = path(arena, child, wanted) {
                tail.insert(0, index);
                return Some(tail);
            }
        }
        None
    }
    let owner = focus_owner(h, case)
        .expect("actual focus owner query")
        .expect("actual focus owner")
        .0;
    let focused = h
        .focused_widget()
        .expect("keyboard entry must have a holder");
    let runtime = h.app().runtime(h.app().primary_window()).unwrap();
    let arena = runtime.arena();
    FocusHolder {
        route: path(&arena, owner, focused).expect("focus holder must be inside case"),
        kind: arena.get(focused).unwrap().type_name().to_owned(),
    }
}
fn resolve_holder(h: &HeadlessHarness<WidgetApp>, case: &Case, holder: &FocusHolder) -> WidgetId {
    let mut id = focus_owner(h, case)
        .unwrap()
        .expect("fresh actual focus owner")
        .0;
    let runtime = h.app().runtime(h.app().primary_window()).unwrap();
    let arena = runtime.arena();
    for index in &holder.route {
        let mut children = Vec::new();
        arena
            .get(id)
            .expect("live owner route")
            .children(&mut children);
        id = *children.get(*index).expect("same fixture child route");
    }
    assert_eq!(
        arena.get(id).unwrap().type_name(),
        holder.kind,
        "semantic focus holder must match"
    );
    id
}

/// Match native pixels at the SAME measured owner-local location. Ring reach
/// can legitimately move an anchored popup; it cannot resize its holder.
/// No resampling or rounding: unsupported fractional placement fails loudly.
fn local_sample(
    sample: impl Fn(u32, u32) -> [u8; 3],
    x: u32,
    y: u32,
    from: Rect,
    to: Rect,
) -> [u8; 3] {
    assert_eq!(
        from.size, to.size,
        "ring comparison must preserve actual owner extent"
    );
    let dx = to.origin.x - from.origin.x;
    let dy = to.origin.y - from.origin.y;
    assert!(
        dx.is_finite() && dy.is_finite() && dx.fract() == 0.0 && dy.fract() == 0.0,
        "exact pixel correspondence requires integral owner translation: {from:?} -> {to:?}"
    );
    let (nx, ny) = (x as i64 + dx as i64, y as i64 + dy as i64);
    let window = crate::style_support::overlay::WIN;
    assert!(
        nx >= 0 && ny >= 0 && nx < window.width as i64 && ny < window.height as i64,
        "owner-local sample must remain inside the actual fixed fixture viewport"
    );
    sample(nx as u32, ny as u32)
}

/// Independent popup ink is not evidence of the holder's outline. A popup
/// containing the holder remains eligible: that is the holder's own scope.
fn independent_popup_ink(h: &HeadlessHarness<WidgetApp>, holder: WidgetId) -> Vec<Rect> {
    let runtime = h.app().runtime(h.app().primary_window()).unwrap();
    let arena = runtime.arena();
    let mut coverage = Vec::new();
    for root in runtime.mounted_popup_ids() {
        let mut ids = vec![root];
        let mut next = 0;
        while next < ids.len() {
            let id = ids[next];
            next += 1;
            if arena
                .visibility(id)
                .eq(&openapp_widget::Visibility::HiddenSubtree)
            {
                continue;
            }
            arena
                .get(id)
                .expect("registered popup owner")
                .children(&mut ids);
        }
        if ids.contains(&holder) {
            continue;
        }
        for id in ids {
            if let Some(rect) = runtime
                .native_paint_envelope_for_test(id)
                .expect("actual popup paint envelope")
            {
                coverage.push(rect);
            }
        }
    }
    coverage
}
fn popup_covers_pixel(coverage: &[Rect], x: u32, y: u32) -> bool {
    coverage.iter().any(|r| {
        (x as f32) >= r.origin.x.floor()
            && (x as f32) < (r.origin.x + r.size.width).ceil()
            && (y as f32) >= r.origin.y.floor()
            && (y as f32) < (r.origin.y + r.size.height).ceil()
    })
}
fn holder_pixel_is_unoccluded(
    x: u32,
    y: u32,
    from: Rect,
    to: Rect,
    a: &[Rect],
    b: &[Rect],
) -> bool {
    !popup_covers_pixel(a, x, y)
        && local_sample(
            |x, y| [u8::from(popup_covers_pixel(b, x, y)); 3],
            x,
            y,
            from,
            to,
        ) == [0; 3]
}
fn has_focus_obligation(body_focus_bearing: bool, delegated: bool) -> bool {
    body_focus_bearing || delegated
}
fn assert_delegated_row_publication<T: std::fmt::Debug + PartialEq>(
    before: &[T],
    after: &[T],
    has_selection: bool,
) {
    assert!(
        has_selection,
        "public ArrowDown must select an actual body row"
    );
    assert_ne!(before, after, "actual body AX row selection must change");
}

/// A base-ring pixel must expose the SAME background in two spatially
/// disjoint offset references. Ring arrivals into background are not base ink.
fn base_ring_pixel(base: [u8; 3], near: [u8; 3], far: [u8; 3]) -> bool {
    base != near && near == far
}
fn far_ring_theme(theme: &Theme) -> Theme {
    assert!(theme.focus_ring.width.is_finite());
    let mut far = theme.clone();
    // At the fixture's asserted1x scale, width plus two AA fringes separates
    // the reference rings. This changes stimulus, not an image tolerance.
    far.focus_ring.offset += RING_NUDGE + theme.focus_ring.width.max(0.0).ceil() + 4.0;
    far
}

/// Actual native submissions from the original focus scope alone. Painter
/// state from every owner still flows through the shared native recorder.
fn focus_scope_native_rectangles(
    h: &mut HeadlessHarness<WidgetApp>,
    owner: WidgetId,
    bounds: Rect,
) -> Vec<[f32; 4]> {
    let window = h.window_id();
    let ids = {
        let runtime = h.app().runtime(window).unwrap();
        let arena = runtime.arena();
        let mut pending = vec![owner];
        let mut ids = std::collections::HashSet::new();
        while let Some(id) = pending.pop() {
            if arena
                .visibility(id)
                .eq(&openapp_widget::Visibility::HiddenSubtree)
            {
                continue;
            }
            assert!(
                ids.insert(id),
                "actual focus subtree must have unique owners"
            );
            arena
                .get(id)
                .expect("live focus scope owner")
                .children(&mut pending);
        }
        ids
    };
    let mut recorder = crate::native_paint_recorder::NativePaintRecorder::for_widgets(ids);
    let runtime = h.app_mut().runtime_mut(window).unwrap();
    runtime.mark_window_paint_dirty_for_test();
    runtime.paint(&mut recorder);
    recorder
        .rectangles
        .into_iter()
        .map(|rect| {
            [
                rect.origin.x - bounds.origin.x,
                rect.origin.y - bounds.origin.y,
                rect.size.width,
                rect.size.height,
            ]
        })
        .collect()
}
fn owner_ring_withdrawn(base: &[[f32; 4]], near: &[[f32; 4]], far: &[[f32; 4]]) -> bool {
    base == near && near == far
}
/// Equality alone would credit an opening ring frozen to one reference's
/// geometry after blur. Require measured opening entries to disappear too.
fn measured_owner_ring_withdrawn(opening: [&[[f32; 4]]; 3], released: [&[[f32; 4]]; 3]) -> bool {
    if opening[0].len() != opening[1].len() || opening[0].len() != opening[2].len() {
        return false;
    }
    let sensitive: Vec<_> = (0..opening[0].len())
        .filter(|&index| {
            opening[0][index] != opening[1][index] && opening[0][index] != opening[2][index]
        })
        .collect();
    !sensitive.is_empty()
        && owner_ring_withdrawn(released[0], released[1], released[2])
        && !sensitive.iter().any(|&index| {
            (0..3).any(|reference| released[reference].contains(&opening[reference][index]))
        })
}
fn assert_focus_repair_matches_full_scene(h: &mut HeadlessHarness<WidgetApp>) {
    let retained = h.framebuffer_rgba();
    let window = h.window_id();
    assert!(h
        .app()
        .runtime(window)
        .unwrap()
        .mark_root_paint_dirty_window_scoped());
    h.tick();
    assert_eq!(
        h.framebuffer_rgba(),
        retained,
        "focus withdrawal must erase old pixels exactly as a full actual-scene redraw"
    );
}

struct Frames {
    /// Pixels (bounds + halo) the keyboard entry changed vs rest.
    changed: Vec<(u32, u32)>,
    /// Of those, the theme ring's: they move with `focus_ring.offset`.
    ring: Vec<(u32, u32)>,
    keyboard: Shot,
    /// The click-focused frame, or `None` when a click does not focus inside.
    pointer: Option<(Shot, Rect)>,
    holder_bounds: Rect,
}

/// Rest → keyboard-entry frames on `theme`, the ring found by moving the ring
/// token, and a click-focused frame.
fn frames(theme: &Theme, case: &Case, bounds: Rect, focused_at_open: bool) -> Frames {
    let shoot = |t: &Theme| {
        let mut h = mount_case(t, case).expect("previously verified actual fixture protocol");
        let rest = Shot::take(&mut h);
        if !focused_at_open {
            enter(&mut h, case.entry);
        }
        let target = holder(&h, case);
        (
            rest,
            Shot::take(&mut h),
            target,
            h.widget_bounds(h.focused_widget().unwrap())
                .expect("actual focused holder bounds"),
            independent_popup_ink(&h, h.focused_widget().unwrap()),
        )
    };
    let (rest, keyboard, target, holder_bounds, popup_ink) = shoot(theme);
    let changed: Vec<(u32, u32)> = region(&keyboard, Some(holder_bounds), None, HALO)
        .into_iter()
        .filter(|&(x, y)| keyboard.px(x, y) != rest.px(x, y))
        .collect();
    let mut nudged = theme.clone();
    nudged.focus_ring.offset += RING_NUDGE;
    let (_, moved, moved_target, moved_bounds, moved_popup_ink) = shoot(&nudged);
    assert_eq!(
        holder_bounds.size, moved_bounds.size,
        "ring token must not resize the holder"
    );
    assert_eq!(
        target, moved_target,
        "ring nudge must retain the same semantic focus holder"
    );
    // A glyph-constrained outline may be unable to move farther into a
    // neighboring glyph. Its stroke must still obey the theme width token.
    let mut zero_width = theme.clone();
    zero_width.focus_ring.width = 0.0;
    let (_, without_ring, without_target, without_bounds, without_popup_ink) = shoot(&zero_width);
    assert_eq!(
        holder_bounds.size, without_bounds.size,
        "ring width cannot resize the holder"
    );
    assert_eq!(
        target, without_target,
        "ring width must retain the semantic focus holder"
    );
    let far = focused_at_open.then(|| shoot(&far_ring_theme(theme)));
    if let Some((_, _, far_target, far_bounds, _)) = &far {
        assert_eq!(
            &target, far_target,
            "far nudge must retain the semantic holder"
        );
        assert_eq!(
            holder_bounds.size, far_bounds.size,
            "far nudge cannot resize the holder"
        );
    }
    // An autofocus fixture has no unfocused rest frame. Its present ring is
    // independently identified by the same theme-token perturbation.
    let candidates = if focused_at_open {
        region(&keyboard, Some(holder_bounds), None, HALO)
    } else {
        changed.clone()
    };
    let ring: Vec<(u32, u32)> = candidates
        .into_iter()
        .filter(|&(x, y)| {
            holder_pixel_is_unoccluded(
                x,
                y,
                holder_bounds,
                moved_bounds,
                &popup_ink,
                &moved_popup_ink,
            )
        })
        .filter(|&(x, y)| {
            let near = local_sample(|x, y| moved.px(x, y), x, y, holder_bounds, moved_bounds);
            if holder_pixel_is_unoccluded(
                x,
                y,
                holder_bounds,
                without_bounds,
                &popup_ink,
                &without_popup_ink,
            ) && local_sample(
                |x, y| without_ring.px(x, y),
                x,
                y,
                holder_bounds,
                without_bounds,
            ) != keyboard.px(x, y)
            {
                return true;
            }
            match &far {
                Some((_, shot, _, far_bounds, far_popup_ink)) => {
                    holder_pixel_is_unoccluded(
                        x,
                        y,
                        holder_bounds,
                        *far_bounds,
                        &popup_ink,
                        far_popup_ink,
                    ) && base_ring_pixel(
                        keyboard.px(x, y),
                        near,
                        local_sample(|x, y| shot.px(x, y), x, y, holder_bounds, *far_bounds),
                    )
                }
                None => near != keyboard.px(x, y),
            }
        })
        .collect();
    // The click lands on the TINT (a collection's selected row) when there is
    // one, so it re-focuses without moving the selection; otherwise on the
    // control's centre.
    let tint: Vec<&(u32, u32)> = changed.iter().filter(|p| !ring.contains(p)).collect();
    let c = match (
        tint.iter().map(|p| p.0).min(),
        tint.iter().map(|p| p.0).max(),
        tint.iter().map(|p| p.1).min(),
        tint.iter().map(|p| p.1).max(),
    ) {
        (Some(x0), Some(x1), Some(y0), Some(y1)) => {
            openapp_geo::Point::new((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0)
        }
        _ => center(bounds),
    };
    let mut h = mount_case(theme, case).expect("previously verified actual fixture protocol");
    let id = resolve_holder(&h, case, &target);
    let hits_holder = |point| h.hit_chain(point).iter().any(|hit| hit.widget == id);
    // A composite tint average may land on a DIFFERENT child (FormDialog's
    // initial checkbox versus the keyboard's button). Require the same holder.
    let c = if hits_holder(c) {
        c
    } else {
        tint.iter()
            .map(|&&(x, y)| openapp_geo::Point::new(x as f32 + 0.5, y as f32 + 0.5))
            .find(|point| hits_holder(*point))
            .unwrap_or_else(|| center(h.widget_bounds(id).expect("actual fresh holder bounds")))
    };
    assert!(
        hits_holder(c),
        "click target must hit the semantic keyboard holder"
    );
    // w5-133: a press never turns a keyboard focus record back — "the ring
    // stays until the next focus move" — so a click on the holder that OPENED
    // focused is not a click focus. The frame is click-focused only when the
    // press ACQUIRES focus: release it first through the program's door. Was
    // (the wave-4 reconcile): the click landed on the already-focused holder
    // of a focused-at-open case (FormDialog), whose ring correctly stayed.
    if focused_at_open && h.focused_widget() == Some(id) {
        let window = h.window_id();
        h.app_mut()
            .runtime_mut(window)
            .expect("the fixture's runtime")
            .set_focus(None);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    {
        let __w606_h = &mut h;
        let __w606_pos = c;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    {
        let __w606_h = &mut h;
        let __w606_pos = c;
        let __w606_button = MouseButton::Left;
        let _ = __w606_h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: __w606_pos,
                button: __w606_button,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = __w606_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_h.tick();
            }
        };
    };
    // Card `w6-05b1`: a release resolves the item under it (press and release
    // are symmetric), so after the click the pointer HOVERS the clicked row; the
    // pointer leaves the window before the shot, so the frame compares focus
    // visuals, not a hover wash.
    let _ = h.dispatch_event(&openapp_platform::UiEvent::MouseLeave);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let pointer = (h.focused_widget() == Some(id)).then(|| {
        let bounds = h.widget_bounds(id).expect("actual pointer-focused holder");
        (Shot::take(&mut h), bounds)
    });
    Frames {
        changed,
        ring,
        keyboard,
        pointer,
        holder_bounds,
    }
}

/// The ring contrast lane R requires of a focused-at-open case: the WCAG
/// non-text minimum.
const RING_CONTRAST: f64 = 3.0;

/// Lane R for a `FocusAtOpen::Yes` case (w5-62): its opened mount — no
/// pointer input, so keyboard modality — is the rest frame and already carries
/// the theme ring. With several focus stops, Tab MOVES the ring (its pixel set
/// changes, stays non-empty, at ≥ 3:1); with ONE stop, the ring is PRESENT at
/// rest (≥ 3:1) and Tab keeps focus on that same widget. The ring's pixels are
/// the ones that move with `focus_ring.offset` (a twin mount on the nudged
/// theme); its contrast is each such pixel against what the nudged frame shows
/// there, the strongest one counting.
fn focus_at_open_ring(theme: &Theme, case: &Case, _bounds: Rect) -> Option<String> {
    use openapp_paint::test_support::contrast::contrast_ratio;
    use openapp_paint::Color;
    let mut nudged = theme.clone();
    nudged.focus_ring.offset += RING_NUDGE;
    let mut h = mount_case(theme, case).expect("previously verified actual fixture protocol");
    let mut n = mount_case(&nudged, case).expect("previously verified actual fixture protocol");
    let mut f = mount_case(&far_ring_theme(theme), case)
        .expect("far reference uses the same actual fixture protocol");
    let order = h.tab_order();
    let n_order = n.tab_order();
    let f_order = f.tab_order();
    let at_open_id = h
        .focused_widget()
        .expect("declared autofocus must focus a real holder");
    let n_at_open = n
        .focused_widget()
        .expect("nudged autofocus must focus a real holder");
    let f_at_open = f
        .focused_widget()
        .expect("far autofocus must focus a real holder");
    let owner = focus_owner(&h, case).unwrap().unwrap().0;
    let n_owner = focus_owner(&n, case).unwrap().unwrap().0;
    let f_owner = focus_owner(&f, case).unwrap().unwrap().0;
    assert!(
        focus_inside(&h, owner),
        "opening must focus its declared actual scope"
    );
    let next = order[(order
        .iter()
        .position(|id| *id == at_open_id)
        .expect("autofocus holder must be in live tab order")
        + 1)
        % order.len()];
    let n_next = n_order[(n_order
        .iter()
        .position(|id| *id == n_at_open)
        .expect("nudged autofocus holder must be in live tab order")
        + 1)
        % n_order.len()];
    let f_next = f_order[(f_order
        .iter()
        .position(|id| *id == f_at_open)
        .expect("far autofocus holder must be in live tab order")
        + 1)
        % f_order.len()];
    let at_open = h.focused_widget();
    let ring_of = |a: &Shot,
                   b: &Shot,
                   c: &Shot,
                   bounds: Rect,
                   nudged_bounds: Rect,
                   far_bounds: Rect,
                   popup_ink: &[Rect],
                   nudged_popup_ink: &[Rect],
                   far_popup_ink: &[Rect]| {
        let px: Vec<(u32, u32)> = region(a, Some(bounds), None, HALO)
            .into_iter()
            .filter(|&(x, y)| {
                holder_pixel_is_unoccluded(x, y, bounds, nudged_bounds, popup_ink, nudged_popup_ink)
            })
            .filter(|&(x, y)| {
                holder_pixel_is_unoccluded(x, y, bounds, far_bounds, popup_ink, far_popup_ink)
            })
            .filter(|&(x, y)| {
                base_ring_pixel(
                    a.px(x, y),
                    local_sample(|x, y| b.px(x, y), x, y, bounds, nudged_bounds),
                    local_sample(|x, y| c.px(x, y), x, y, bounds, far_bounds),
                )
            })
            .collect();
        let contrast = px
            .iter()
            .map(|&(x, y)| {
                let ([r, g, b0], [r2, g2, b2]) = (
                    a.px(x, y),
                    local_sample(|x, y| b.px(x, y), x, y, bounds, nudged_bounds),
                );
                contrast_ratio(Color::rgb(r, g, b0), Color::rgb(r2, g2, b2))
            })
            .fold(1.0, f64::max);
        (px, contrast)
    };
    let actual_bounds = |h: &HeadlessHarness<WidgetApp>| {
        focus_owner(h, case).unwrap().expect("actual focus scope").1
    };
    let (bounds, nudged_bounds, far_bounds) =
        (actual_bounds(&h), actual_bounds(&n), actual_bounds(&f));
    let popup_ink = independent_popup_ink(&h, at_open_id);
    let nudged_popup_ink = independent_popup_ink(&n, n_at_open);
    let far_popup_ink = independent_popup_ink(&f, f_at_open);
    let (rest, rest_contrast) = ring_of(
        &Shot::take(&mut h),
        &Shot::take(&mut n),
        &Shot::take(&mut f),
        bounds,
        nudged_bounds,
        far_bounds,
        &popup_ink,
        &nudged_popup_ink,
        &far_popup_ink,
    );
    let leaves_scope = !h.focus_path(next).contains(&owner);
    let opening_owner_geometry = if leaves_scope {
        assert!(
            !n.focus_path(n_next).contains(&n_owner) && !f.focus_path(f_next).contains(&f_owner),
            "all references must leave the same semantic focus scope"
        );
        let opening = focus_scope_native_rectangles(&mut h, owner, bounds);
        let n_opening = focus_scope_native_rectangles(&mut n, n_owner, nudged_bounds);
        let f_opening = focus_scope_native_rectangles(&mut f, f_owner, far_bounds);
        assert!(!owner_ring_withdrawn(&opening,&n_opening,&f_opening),
            "positive control: actual original-owner ring submissions must respond to the token before Tab");
        assert_eq!(opening.len(), n_opening.len());
        assert_eq!(opening.len(), f_opening.len());
        Some([opening, n_opening, f_opening])
    } else {
        None
    };
    // The public tab order already honors the active modal/popup scope.
    // A nonmodal presenter's next stop may legitimately be outside its body.
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = n.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = n.now();
        for _ in 0..__w606_frame_count {
            let _ = n.tick();
        }
    };
    let _ = f.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = f.now();
        for _ in 0..__w606_frame_count {
            let _ = f.tick();
        }
    };
    assert_eq!(
        h.focused_widget(),
        Some(next),
        "real Tab must follow actual scoped order"
    );
    assert_eq!(
        n.focused_widget(),
        Some(n_next),
        "nudged real Tab must follow actual scoped order"
    );
    assert_eq!(
        f.focused_widget(),
        Some(f_next),
        "far real Tab must follow actual scoped order"
    );
    let (bounds, nudged_bounds, far_bounds) =
        (actual_bounds(&h), actual_bounds(&n), actual_bounds(&f));
    let popup_ink = independent_popup_ink(&h, at_open_id);
    let nudged_popup_ink = independent_popup_ink(&n, n_at_open);
    let far_popup_ink = independent_popup_ink(&f, f_at_open);
    let (tabbed, tabbed_contrast) = ring_of(
        &Shot::take(&mut h),
        &Shot::take(&mut n),
        &Shot::take(&mut f),
        bounds,
        nudged_bounds,
        far_bounds,
        &popup_ink,
        &nudged_popup_ink,
        &far_popup_ink,
    );
    if rest.is_empty() || rest_contrast < RING_CONTRAST {
        return Some(format!(
            "R  {}: autofocus must present a token-responsive ring, {}px at{rest_contrast:.2}:1",
            case.name,
            rest.len()
        ));
    }
    if !focus_inside(&h, owner) {
        assert!(
            leaves_scope,
            "focus must leave through the already verified exact Tab successor"
        );
        // A newly focused foreign root can paint its ring behind/near this
        // presenter. Prove withdrawal by actual owner submissions, then prove
        // there are no retained stale pixels with exact full-scene parity.
        assert_focus_repair_matches_full_scene(&mut h);
        assert_focus_repair_matches_full_scene(&mut n);
        assert_focus_repair_matches_full_scene(&mut f);
        let released = focus_scope_native_rectangles(&mut h, owner, bounds);
        let n_released = focus_scope_native_rectangles(&mut n, n_owner, nudged_bounds);
        let f_released = focus_scope_native_rectangles(&mut f, f_owner, far_bounds);
        let opening = opening_owner_geometry
            .as_ref()
            .expect("positive opening owner evidence");
        (!measured_owner_ring_withdrawn(
            [opening[0].as_slice(),opening[1].as_slice(),opening[2].as_slice()],
            [released.as_slice(),n_released.as_slice(),f_released.as_slice()])).then(||
            format!("R  {}: original owner still submits its measured opening ring after exact Tab left its scope",case.name))
    } else if Some(next) == at_open {
        (tabbed.is_empty() || tabbed_contrast < RING_CONTRAST).then(|| {
            format!(
                "R  {}: Tab retained its sole scoped holder but lost the theme ring",
                case.name
            )
        })
    } else {
        (tabbed.is_empty()||tabbed==rest||tabbed_contrast<RING_CONTRAST).then(||format!("R  {}: Tab moved to another actual scoped holder but did not move a nonempty contrast-qualified ring",case.name))
    }
}

#[test]
fn every_focusable_control_shows_a_focus_visual() {
    let (failures, reached) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = Theme::light();
        let family = text_family();
        assert!(
            family.contains("TextField") && family.contains("NumberField"),
            "harness control: the derived text family {family:?} must include the field family"
        );
        let mut failures = Vec::new();
        let mut reached = Vec::new();
        for case in roster() {
            let mut h = match mount_case(&theme, &case) {
                Ok(h) => h,
                Err(error) => {
                    failures.push(format!(
                        "A  {}: actual fixture protocol failed: {error}",
                        case.name
                    ));
                    continue;
                }
            };
            let owner = match case_owner(&h, &case) {
                Ok(Some(owner)) => Some(owner),
                Ok(None) => {
                    failures.push(format!(
                        "A  {}: missing actual {} fixture owner",
                        case.name,
                        observed_type(&case)
                    ));
                    continue;
                }
                Err(error) => {
                    failures.push(format!("A  {error}"));
                    continue;
                }
            };
            let delegation = delegated_focus_owner(&h, &case).expect("actual popup focus relation");
            let delegated = delegation.is_some();
            let mut a = ax(&h, owner.map(|(id, _)| id));
            if let Some((holder, _)) = delegation {
                a.silent_stops.extend(ax(&h, Some(holder)).silent_stops);
            }
            // Lane A, converse: what the keyboard reaches, AT can name.
            for stop in &a.silent_stops {
                failures.push(format!(
                    "A  {}: the Tab stop {stop} publishes no focusable AX role (itself or its items)",
                    case.name
                ));
            }
            if !has_focus_obligation(a.focus_bearing, delegated) {
                continue;
            }
            if let KeyboardEntry::Trigger { trigger, .. } = case.entry {
                // Popup content: the keyboard's position is the row it
                // highlights, published as the focused / selected item of a
                // widget of the case's type. The ring lanes do not apply.
                let mut t = mount(&theme, trigger);
                enter(&mut t, case.entry);
                // Card `w6-05b1` RE-POINT (not a weakening): a highlighted row
                // may be an ITEM its host publishes (a Menu's rows are its
                // items) — then the host itself must be of the case's type.
                let landed = t.ax_hits().iter().any(|n| {
                    openapp_a11y::role_is_focusable(n.node.role)
                        && (n.node.state.focused || n.node.state.selected)
                        && match n.target {
                            openapp_platform::AxTarget::Widget(w) => t
                                .focus_path(w)
                                .iter()
                                .any(|&p| type_of(&t, p).as_deref() == Some(case.type_name)),
                            openapp_platform::AxTarget::Item { owner, .. } => {
                                type_of(&t, owner).as_deref() == Some(case.type_name)
                            }
                        }
                });
                if landed {
                    reached.push(case.name);
                } else {
                    failures.push(format!(
                        "A  {}: its declared entry {:?} highlights no row of a {}",
                        case.name, case.entry, case.type_name
                    ));
                }
                continue;
            }
            // Lane A: observe the mounted owner, not fixed-frame probes.
            let Some((_id, bounds)) = owner else {
                failures.push(format!(
                    "A  {}: focus-bearing case has no actual {} owner",
                    case.name,
                    observed_type(&case)
                ));
                continue;
            };
            if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                failures.push(format!(
                    "A  {}: actual focus-bearing owner has empty native bounds {bounds:?}",
                    case.name
                ));
                continue;
            }
            let focused_at_open = case.focus_at_open == FocusAtOpen::Yes || delegated;
            if !focused_at_open {
                enter(&mut h, case.entry);
            }
            let focus_id = focus_owner(&h, &case)
                .expect("actual focus owner")
                .expect("actual focus scope")
                .0;
            if !focus_inside(&h, focus_id) {
                let got = h
                    .focused_widget()
                    .map(|f| type_of(&h, f).unwrap_or_else(|| format!("{f:?}")))
                    .unwrap_or_else(|| "nothing".into());
                failures.push(format!(
                    "A  {}: its declared entry {:?} does not land focus inside it (focused: {got})",
                    case.name, case.entry
                ));
                continue;
            }
            verify_delegated_row_navigation(&mut h, &case);
            let text_entry = h.focused_caret_visible().is_some()
                || h.focused_widget()
                    .and_then(|f| type_of(&h, f))
                    .is_some_and(|t| family.contains(&t));
            drop(h);
            reached.push(case.name);

            let f = frames(&theme, &case, bounds, focused_at_open);
            if focused_at_open {
                // Lane R for a case FOCUSED WHEN IT OPENS (w5-62): the ring is
                // already on the opened mount, so it is read there, not from a
                // Tab that "adds" it.
                if let Some(failure) = focus_at_open_ring(&theme, &case, bounds) {
                    failures.push(failure);
                }
            } else {
                if f.changed.is_empty() {
                    failures.push(format!(
                        "A  {}: keyboard focus lands on it but NOTHING changes within its bounds + {HALO}px",
                        case.name
                    ));
                    continue;
                }
                // Lane R: the theme ring.
                if f.ring.is_empty() {
                    failures.push(format!(
                        "R  {}: keyboard focus changes {} px but paints no THEME ring (none of them \
                         move with focus_ring.offset) — a private focus visual",
                        case.name,
                        f.changed.len()
                    ));
                }
            }
            let Some((pointer, pointer_bounds)) = &f.pointer else {
                continue;
            };
            let same = |&(x, y): &(u32, u32)| {
                local_sample(
                    |x, y| pointer.px(x, y),
                    x,
                    y,
                    f.holder_bounds,
                    *pointer_bounds,
                ) == f.keyboard.px(x, y)
            };
            if text_entry {
                continue;
            }
            // Lane K: the ring is keyboard-only (the text family excepted).
            let kept = f.ring.iter().filter(|p| same(p)).count();
            if kept * 2 > f.ring.len() {
                failures.push(format!(
                    "K  {}: a CLICK-focused frame keeps {kept} of the {} ring pixels — the ring is \
                     not keyboard-only",
                    case.name,
                    f.ring.len()
                ));
            }
            // Lane T: outside the ring, focus is the any-focus tint.
            let tint: Vec<(u32, u32)> = f
                .changed
                .iter()
                .copied()
                .filter(|p| !f.ring.contains(p))
                .collect();
            let lost = tint.iter().filter(|p| !same(p)).count();
            if lost > SLIVER && lost * 2 > tint.len() {
                failures.push(format!(
                    "T  {}: {lost} of the {} px keyboard focus changes outside the theme ring \
                     vanish on a CLICK focus — a keyboard-only visual outside the ring",
                    case.name,
                    tint.len()
                ));
            }
        }
        (failures, reached)
    });
    eprintln!(
        "keyboard-reached roster widgets ({}): {}",
        reached.len(),
        reached.join(", ")
    );
    assert!(
        !reached.is_empty(),
        "harness control: no declared entry reached any roster widget"
    );
    assert!(
        failures.is_empty(),
        "{} focus-visual failure(s):\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

/// A text field whose focus slot declares a much wider padding: its content
/// moves when the LAYOUT believes it is focused.
fn tf_focus_padded() -> Box<dyn openapp_widget::Widget> {
    use openapp_style::Styleable;
    Box::new(
        openapp_widgets::text_field(openapp_text::EditHistory::new(
            openapp_text::GapBuffer::from("hello".to_string()),
        ))
        .focus_style(
            openapp_style::Style::default().with_padding(openapp_geo::Insets::symmetric(4.0, 40.0)),
        )
        .build(),
    )
}

fn ta_focus_padded() -> Box<dyn openapp_widget::Widget> {
    use openapp_style::Styleable;
    Box::new(
        openapp_widgets::text_area(openapp_text::EditHistory::new(
            openapp_text::GapBuffer::from("hello".to_string()),
        ))
        .focus_style(
            openapp_style::Style::default().with_padding(openapp_geo::Insets::symmetric(4.0, 40.0)),
        )
        .build(),
    )
}

/// The leftmost dark (text-ink) column inside `r`.
fn text_left(shot: &Shot, r: Rect) -> Option<u32> {
    region(shot, Some(r), None, 0.0)
        .into_iter()
        .filter(|&(x, y)| {
            let [r, g, b] = shot.px(x, y);
            (u32::from(r) + u32::from(g) + u32::from(b)) < 3 * 110
        })
        .map(|(x, _)| x)
        .min()
}

/// **Lane L — the text family lays out the focus it paints** (card `w5-42`).
///
/// A text-family editor whose focus slot declares its own padding must place
/// its content by the SAME focus its paint shows: one producer, the runtime's
/// FOCUS bit. Checked after every route that moves focus or the window's
/// focus: Tab, a click, and a window blur / refocus (widget-level focus
/// survives a window blur, like a native first responder). For each frame,
/// paint's view is "the ring is painted" (pixels outside the bounds changed
/// against rest) and layout's view is "the content sits at the focused
/// inset".
///
/// Instrumented before w5-42 (base 945b55567): every route AGREED (the window
/// blur does not reach the editor's private mirror), so this lane was green
/// before the fix and guards the one-producer version; the source arm
/// `conf_3 no_widget_keeps_a_private_focus_mirror` is the RED witness.
#[test]
fn the_text_family_lays_out_the_focus_it_paints() {
    let failures = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = Theme::light();
        let mut failures = Vec::new();
        for (name, ty, build) in [
            (
                "TextField",
                "TextField",
                tf_focus_padded as fn() -> Box<dyn openapp_widget::Widget>,
            ),
            (
                "TextArea",
                "TextArea",
                ta_focus_padded as fn() -> Box<dyn openapp_widget::Widget>,
            ),
        ] {
            let mut h = mount(&theme, build);
            let Some(bounds) = locate(&h, ty) else {
                failures.push(format!("{name}: not located"));
                continue;
            };
            let rest = Shot::take(&mut h);
            let rest_x = text_left(&rest, bounds);
            // The halo band OUTSIDE the bounds, where the text family's ring
            // sits (`region`'s hole grows by the halo too, so it cannot
            // express this band).
            let outside = |x: u32, y: u32| {
                let (fx, fy) = (x as f32, y as f32);
                fx < bounds.origin.x
                    || fy < bounds.origin.y
                    || fx >= bounds.origin.x + bounds.size.width
                    || fy >= bounds.origin.y + bounds.size.height
            };
            let ring = |shot: &Shot| {
                region(shot, Some(bounds), None, HALO)
                    .into_iter()
                    .any(|(x, y)| outside(x, y) && shot.px(x, y) != rest.px(x, y))
            };
            let mut check = |h: &mut HeadlessHarness<WidgetApp>, route: &str| {
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let shot = Shot::take(h);
                let painted = ring(&shot);
                let laid_out = text_left(&shot, bounds) != rest_x;
                if painted != laid_out {
                    failures.push(format!(
                        "{name} after {route}: paint shows focus = {painted}, layout places the \
                         content at the {} inset",
                        if laid_out { "focused" } else { "resting" }
                    ));
                }
            };
            let _ = h.press_key(Key::Tab);
            check(&mut h, "Tab");
            // The window's focus, as the platform delivers it (`HeadlessEnv::
            // set_window_focused` sends exactly this event).
            let _ = h.dispatch_event(&openapp_platform::event::UiEvent::FocusLost);
            check(&mut h, "a window blur");
            let _ = h.dispatch_event(&openapp_platform::event::UiEvent::FocusGained);
            check(&mut h, "the window refocusing");
            let c = center(bounds);
            {
                let __w606_h = &mut h;
                let __w606_pos = c;
                let __w606_button = MouseButton::Left;
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: __w606_pos,
                        button: __w606_button,
                        modifiers: openapp_platform::Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_h.tick();
                    }
                };
            };
            {
                let __w606_h = &mut h;
                let __w606_pos = c;
                let __w606_button = MouseButton::Left;
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: __w606_pos,
                        button: __w606_button,
                        modifiers: openapp_platform::Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = __w606_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_h.tick();
                    }
                };
            };
            check(&mut h, "a click");
        }
        failures
    });
    assert!(
        failures.is_empty(),
        "{} layout/paint focus disagreement(s):\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

// ─── The composed-focus rule, (b): template content (card `w5-74`) ──────────

/// Pixels of the theme ring's colour inside `table`, split into the band of
/// `band` px along its edge (where the host's own ring lies) and the rest.
fn ring_pixels(h: &mut HeadlessHarness<WidgetApp>, table: Rect, band: f32) -> (usize, usize) {
    let theme = Theme::light();
    let ring = openapp_style::defaults::focus_outline(&theme)
        .resolve(&theme)
        .color;
    let (pw, _) = h.physical_size();
    let sf = pw as f32 / crate::style_support::overlay::WIN.width;
    let rgba = h.framebuffer_rgba();
    let (x0, y0) = ((table.origin.x * sf) as u32, (table.origin.y * sf) as u32);
    let x1 = ((table.origin.x + table.size.width) * sf) as u32;
    let y1 = ((table.origin.y + table.size.height) * sf) as u32;
    let (mut edge, mut inside) = (0, 0);
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * pw + x) * 4) as usize;
            if [rgba[o], rgba[o + 1], rgba[o + 2]] == [ring.r(), ring.g(), ring.b()] {
                let d = (x - x0).min(x1 - 1 - x).min(y - y0).min(y1 - 1 - y) as f32 / sf;
                if d <= band {
                    edge += 1
                } else {
                    inside += 1
                }
            }
        }
    }
    (edge, inside)
}

/// Rule (b), K3: a template's OWN parts stay template content. A cell
/// template that nests a Button inside a container (the container paints its
/// child through `paint_detached`) paints no focus ring when the host takes
/// keyboard focus: the theme ring's colour appears only in the host's edge
/// band. (A Secondary button: its fill is not the ring's colour.)
#[test]
fn a_template_and_its_own_parts_read_no_host_focus() {
    use openapp_signals::Signal;
    use openapp_widget::Styled;
    use openapp_widgets::{button, container, table_view, ButtonVariant};
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                table_view(crate::style_support::roster::sweep_table_filled()).cell_template(
                    |_, _, _| {
                        container()
                            .padding(openapp_geo::Insets::uniform(2.0))
                            .body(button("Go").variant(ButtonVariant::Secondary))
                    },
                ),
            )
        })
        .theme(Signal::new(Theme::light()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = crate::style_support::overlay::WIN;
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
        let table = locate(&h, "TableView").expect("premise: the table is laid out");
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (edge, inside) = ring_pixels(&mut h, table, 4.0);
        assert!(
            edge > 0,
            "premise: the table (the focus holder) paints the theme ring at its edge"
        );
        assert_eq!(
            inside, 0,
            "a cell template's nested Button painted {inside} px of the focus ring inside the table — \
             template content read the host's focus as its own"
        );
    });
}

/// Rule (b), K2 — re-pointed by card `w6-05b2-ii`: ONE view for paint and
/// geometry. Both pseudo-state readers — the paint read (`read_id`, behind
/// `read`) and the geometry-pass read (`read_pseudo_state_geometry`) — read
/// the arena as it is (`read_arena`). A template is a MOUNTED node reading its
/// own state, so the host mask and its predicate are asserted absent.
#[test]
fn paint_and_geometry_read_one_arena_view() {
    // Re-pointed by card api-leftovers-5: `PseudoStateRead` (and its `read_id`)
    // moved to openapp-widget's `pseudo_state_read.rs`; the geometry free fn
    // stays in openapp-widgets' `pseudo_state_paint.rs`. The pin reads both.
    let read = |path: std::path::PathBuf| {
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    };
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = read(manifest.join("src/pseudo_state_paint.rs"))
        + "\n"
        + &read(manifest.join("../openapp-widget/src/pseudo_state_read.rs"));
    let body = |sig: &str| -> String {
        let at = src.find(sig).unwrap_or_else(|| {
            panic!("`{sig}` is gone from pseudo_state_paint.rs / pseudo_state_read.rs")
        });
        let open = at + src[at..].find('{').expect("a body");
        let mut depth = 0usize;
        for (i, ch) in src[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return src[open..open + i + 1].to_string();
                    }
                }
                _ => {}
            }
        }
        panic!("unbalanced body of `{sig}`");
    };
    assert!(
        body("pub fn read_id(").contains("Self::read_arena("),
        "the paint reader must read the arena as it is, `read_arena`"
    );
    assert!(
        body("pub fn read_pseudo_state_geometry(").contains("read_arena("),
        "the geometry reader must read the arena as it is, `read_arena`"
    );
    let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !code.contains("fn read_node(") && !code.contains("in_template_content"),
        "the detached-template mask (`read_node`, `in_template_content`) is retired: a template \
         is a mounted node and reads its own state"
    );
}

#[test]
fn owner_local_pixel_sampling_preserves_translation_and_rejects_resize_or_missing_ink() {
    let a = Rect::new(24.0, 57.0, 220.0, 58.0);
    let b = Rect::new(24.0, 59.0, 220.0, 58.0);
    let ink = [11, 37, 91];
    assert_eq!(
        local_sample(
            |x, y| if (x, y) == (30, 62) { ink } else { [0; 3] },
            30,
            60,
            a,
            b
        ),
        ink
    );
    assert_ne!(
        local_sample(|_, _| [0; 3], 30, 60, a, b),
        ink,
        "alignment cannot hide missing artwork"
    );
    assert!(std::panic::catch_unwind(|| local_sample(
        |_, _| ink,
        30,
        60,
        a,
        Rect::new(24.0, 59.0, 221.0, 58.0)
    ))
    .is_err());
    assert!(
        std::panic::catch_unwind(|| local_sample(
            |_, _| ink,
            30,
            60,
            a,
            Rect::new(24.0, 59.5, 220.0, 58.0)
        ))
        .is_err(),
        "fractional shifts require a separate exact oracle, never resampling"
    );
}

#[test]
fn a_shifted_registered_popup_without_holder_ink_is_not_a_focus_ring() {
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let case = roster()
            .into_iter()
            .find(|case| case.name == "ComboboxBody")
            .expect("actual delegated popup fixture");
        let capture = |theme: &Theme| {
            let mut h = mount_case(theme, &case).unwrap();
            assert!(delegated_focus_owner(&h, &case).unwrap().is_some());
            let holder = h.focused_widget().unwrap();
            let bounds = h.widget_bounds(holder).unwrap();
            let coverage = independent_popup_ink(&h, holder);
            assert!(
                !coverage.is_empty(),
                "negative uses an actual registered independent popup"
            );
            (Shot::take(&mut h), bounds, coverage)
        };
        let theme = Theme::light();
        let mut nudged = theme.clone();
        nudged.focus_ring.offset += RING_NUDGE;
        // Sequential lifetimes avoid transporting arena IDs between apps.
        let (a, bounds, coverage) = capture(&theme);
        let (b, moved, moved_coverage) = capture(&nudged);
        assert_eq!(
            bounds, moved,
            "this whole-window negative control requires a stationary actual holder"
        );
        assert_ne!(
            coverage, moved_coverage,
            "actual anchor-reach change must move popup ink"
        );
        let only_popup = |shot: &Shot, coverage: &[Rect], x, y| {
            if popup_covers_pixel(coverage, x, y) {
                shot.px(x, y)
            } else {
                [126; 3]
            }
        };
        let mut changed = 0;
        let mut eligible = 0;
        for (x, y) in region(&a, None, None, 0.0) {
            if only_popup(&a, &coverage, x, y)
                != local_sample(
                    |x, y| only_popup(&b, &moved_coverage, x, y),
                    x,
                    y,
                    bounds,
                    moved,
                )
            {
                changed += 1;
                eligible += usize::from(holder_pixel_is_unoccluded(
                    x,
                    y,
                    bounds,
                    moved,
                    &coverage,
                    &moved_coverage,
                ));
            }
        }
        assert!(
            changed > 0,
            "popup-only capture must retain real shifted artwork"
        );
        assert_eq!(
            eligible, 0,
            "with holder ink absent, independent popup motion cannot qualify as its ring"
        );
    });
}

#[test]
fn missing_body_ax_cannot_skip_a_proven_delegated_focus_holder() {
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let case = roster()
            .into_iter()
            .find(|case| case.name == "ComboboxBody")
            .unwrap();
        let mut h = mount_case(&Theme::light(), &case).unwrap();
        let delegated = delegated_focus_owner(&h, &case).unwrap().is_some();
        assert!(
            delegated,
            "control uses the actual registered body/anchor relation"
        );
        assert!(
            has_focus_obligation(false, delegated),
            "missing body AX must still run delegated obligations"
        );
        assert!(
            std::panic::catch_unwind(|| assert_delegated_row_publication::<u8>(&[], &[], false))
                .is_err(),
            "once reached, missing AX rows must fail instead of becoming an exemption"
        );
        verify_delegated_row_navigation(&mut h, &case);
    });
}

#[test]
fn autofocus_reference_pixels_exclude_shifted_background_and_missing_base_ring() {
    let background = [245, 245, 247];
    let ink = [20, 70, 180];
    let aa = [130, 160, 210];
    // Actual base ink, near-only arrival, far-only arrival, unchanged content.
    let base = [ink, background, background, aa];
    let near = [background, ink, background, aa];
    let far = [background, background, ink, aa];
    let attributed = |base: &[[u8; 3]; 4]| {
        (0..4)
            .filter(|&i| base_ring_pixel(base[i], near[i], far[i]))
            .collect::<Vec<_>>()
    };
    assert_eq!(attributed(&base), vec![0]);
    let missing = [background, background, background, aa];
    assert!(
        attributed(&missing).is_empty(),
        "two shifted rings cannot fabricate missing base-ring ink"
    );
    assert!(!base_ring_pixel(background, ink, background));
    assert!(!base_ring_pixel(background, background, ink));
    assert!(
        !base_ring_pixel(ink, background, aa),
        "unstable reference background cannot qualify"
    );
    let removed_pointer = missing;
    assert_eq!(
        attributed(&base)
            .into_iter()
            .filter(|&i| removed_pointer[i] == base[i])
            .count(),
        0,
        "removing the base ring retains no falsely attributed background pixels"
    );
}

#[test]
fn delegated_focus_scope_is_explicit_and_invalid_descriptors_fail_loudly() {
    crate::common::on_main(|| {
        use crate::style_support::new_fixture_support::{Contract, Open};
        use crate::style_support::roster::FocusScope;
        openapp_text::install_default_text_model_registry_factory();
        let mut case = roster()
            .into_iter()
            .find(|case| case.focus_scope == FocusScope::AnchoredEditingTrigger)
            .expect("the roster must declare its editing delegation");
        let mut h = mount_case(&Theme::light(), &case).unwrap();
        assert!(
            delegated_focus_owner(&h, &case).unwrap().is_some(),
            "positive actual popup/anchor/editing ownership"
        );
        case.focus_scope = FocusScope::Observed;
        assert!(
            delegated_focus_owner(&h, &case).unwrap().is_none(),
            "nonfocusable popup alone must never infer delegation"
        );
        case.focus_scope = FocusScope::AnchoredEditingTrigger;
        let contract = case.fixture_contract;
        case.fixture_contract = Contract::Mounted;
        assert!(delegated_focus_owner(&h, &case)
            .unwrap_err()
            .contains("PopupBody"));
        case.fixture_contract = Contract::PopupBody {
            trigger: "MissingDeclaredTrigger",
            observed: observed_type(&case),
            open: Open::InputField,
        };
        assert!(
            delegated_focus_owner(&h, &case).is_err(),
            "wrong declared trigger cannot become another scope"
        );
        case.fixture_contract = contract;
        let window = h.window_id();
        h.app_mut().runtime_mut(window).unwrap().blur();
        assert!(
            delegated_focus_owner(&h, &case).is_err(),
            "missing live editing focus cannot silently fall back to the body"
        );
        drop(h);
        let mut own_case = roster()
            .into_iter()
            .find(|case| {
                case.focus_at_open == FocusAtOpen::Yes
                    && matches!(
                        case.fixture_contract,
                        Contract::PopupBody {
                            open: Open::Visible,
                            ..
                        }
                    )
            })
            .expect("positive independently focused popup fixture");
        let own = mount_case(&Theme::light(), &own_case).unwrap();
        own_case.focus_scope = FocusScope::AnchoredEditingTrigger;
        assert!(
            delegated_focus_owner(&own, &own_case).is_err(),
            "a body holding its own focus cannot be misdeclared as delegated editing"
        );
        assert_eq!(
            roster()
                .into_iter()
                .filter(|case| case.focus_scope == FocusScope::AnchoredEditingTrigger)
                .count(),
            1,
            "only the explicitly declared editing-body fixture opts in"
        );
    });
}

#[test]
fn owner_withdrawal_requires_the_original_ring_submissions_to_disappear() {
    let body = [24.0, 0.0, 220.0, 30.0];
    let base = [body, [22.0, -2.0, 224.0, 34.0]];
    let near = [body, [20.0, -4.0, 228.0, 38.0]];
    let far = [body, [14.0, -10.0, 240.0, 50.0]];
    assert!(
        !owner_ring_withdrawn(&base, &near, &far),
        "a retained original-owner ring must fail"
    );
    assert!(
        !owner_ring_withdrawn(&[body], &near, &[body]),
        "one stale reference must fail too"
    );
    assert!(
        owner_ring_withdrawn(&[body], &[body], &[body]),
        "stable owner body is allowed after withdrawal"
    );
    let opening = [base.as_slice(), near.as_slice(), far.as_slice()];
    assert!(!measured_owner_ring_withdrawn(opening,[base.as_slice(),base.as_slice(),base.as_slice()]),
        "a ring frozen to the original base geometry must fail even though all released sequences agree");
    assert!(
        !measured_owner_ring_withdrawn(
            opening,
            [near.as_slice(), near.as_slice(), near.as_slice()]
        ),
        "freezing to a different opening reference must also fail"
    );
    assert!(!measured_owner_ring_withdrawn(
        opening,
        [base.as_slice(), near.as_slice(), far.as_slice()]
    ));
    let cleared = [body];
    assert!(measured_owner_ring_withdrawn(
        opening,
        [cleared.as_slice(); 3]
    ));
    assert!(
        !measured_owner_ring_withdrawn([cleared.as_slice(); 3], [cleared.as_slice(); 3]),
        "absence with no positive opening-ring evidence is not a proof"
    );
}

#[test]
fn nested_item_roles_belong_to_the_composite_stop_but_siblings_do_not() {
    use openapp_widget::Sizable as _;
    on_main(|| {
        let app = WidgetApp::new(|| {
            let mut model = openapp_model::MapTreeModel::new(0u32, "root".to_owned());
            model.insert_child(0, 1, "first".to_owned()).unwrap();
            WidgetApp::root(
                openapp_widgets::column()
                    .child(
                        openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
                            .width(200.0)
                            .height(80.0),
                    )
                    .child(openapp_widgets::button("unrelated")),
            )
        })
        .theme(openapp_signals::Signal::new(Theme::light()));
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let owner = h.find(openapp_platform::query::Query::type_name("ColumnView"))[0].owner;
        let positive = ax(&h, Some(owner));
        assert!(positive.focus_bearing);
        assert!(
            positive.silent_stops.is_empty(),
            "real nested TreeItems identify the ColumnView stop"
        );
        // A hidden leaf has no descendant item roles. Its visible sibling
        // must not conceal that leaf's missing accessibility publication.
        let app = WidgetApp::new(|| {
            use openapp_widget::Accessible as _;
            WidgetApp::root(
                openapp_widgets::column()
                    .child(openapp_widgets::button("hidden stop").accessibility_hidden())
                    .child(openapp_widgets::button("unrelated")),
            )
        })
        .theme(openapp_signals::Signal::new(Theme::light()));
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 320.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let buttons = h.find(openapp_platform::query::Query::type_name("Button"));
        assert_eq!(buttons.len(), 2);
        let owner = buttons[0].owner;
        assert!(
            h.tab_order().contains(&owner),
            "negative fixture retains its keyboard stop"
        );
        assert!(
            h.ax_hits()
                .iter()
                .any(|hit| hit.node.name.as_deref() == Some("unrelated")),
            "negative fixture has an unrelated published role"
        );
        assert_eq!(
            ax(&h, Some(owner)).silent_stops,
            vec!["Button"],
            "unrelated roles cannot conceal missing AX for the keyboard stop"
        );
    });
}
