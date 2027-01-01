//! Three-phase event dispatch (capture / target / bubble).
//!
//! For events with spatial targets (mouse), the runtime calls
//! [`crate::hit_test`] to compute a root-first `target_path` and
//! then calls [`dispatch`] with that path. For events without spatial
//! targets (keyboard / IME), the runtime computes the focused widget's
//! ancestor chain via [`crate::FocusManager`] and passes it as
//! `target_path`. Either way, the function is purely path-driven —
//! whether the path was computed by hit-test or focus-lookup is the
//! caller's concern.
//!
//! # Dispatch algorithm
//!
//! Given `target_path = [root, ..., target's parent, target]`:
//!
//! 1. **CAPTURE** — call `Widget::capture` on each ancestor in
//!    `target_path[..len-1]` in declaration order (root → target's
//!    parent). First `EventResult::Handled` short-circuits the entire
//!    dispatch; the function returns `Handled`.
//! 2. **TARGET** — call `Widget::handle` on `target_path.last()`. If
//!    it returns `Handled`, dispatch ends (returns `Handled`). If
//!    `Ignored`, dispatch continues to the bubble phase.
//! 3. **BUBBLE** — call `Widget::handle` on each ancestor in
//!    `target_path[..len-1].iter().rev()` (target's parent → root). First
//!    `Handled` short-circuits.
//!
//! # Empty `target_path`
//!
//! An empty path means the event hits no widget; the dispatcher returns
//! `EventResult::Ignored` immediately for spatial events. For non-spatial
//! events (keyboard / IME) callers pass the focused-widget path produced
//! from [`crate::FocusManager::focused`]; with no focused widget the path is
//! empty, and the function returns `Ignored` unless a global interceptor
//! claims the event.
//!
//! # Stale ids in `target_path`
//!
//! If any id in the path no longer resolves in `arena` (the widget was
//! removed mid-dispatch), the dispatcher treats that hop as an `Ignored`
//! return and continues to the next phase: a widget removed mid-dispatch is
//! benign.

use openapp_platform::event::{EventResult, MouseButton, UiEvent};

use crate::arena::WidgetArena;
use crate::event::EventCtx;
use crate::hit_test::WidgetBounds;
#[cfg(test)]
use crate::interception::EventFilter;

use crate::widget::Widget;
use openapp_geo::WidgetId;
use openapp_trace::SpanId;
use std::collections::HashMap;

/// Dispatch a single [`UiEvent`] to the widgets along `target_path`,
/// implementing the three-phase capture / target / bubble flow.
///
/// **`target_path` ordering:** root-first per
/// [`crate::hit_test::hit_test`] — index `0` is the root, last
/// index is the innermost target. An empty path means the event hits no
/// widget; the dispatcher returns [`EventResult::Ignored`] immediately
/// for spatial events. For non-spatial events (keyboard / IME) callers
/// pass the focused-widget path produced from
/// [`crate::FocusManager::focused`]; with no focused widget the path is
/// empty and the function returns [`EventResult::Ignored`] unless a global
/// interceptor claims the event (see **Empty `target_path`** below).
///
/// **Phase order:**
///
/// 1. CAPTURE — call `Widget::capture` on each ancestor in
///    `target_path[..len-1]` in declaration order (root → target's
///    parent). First `Handled` short-circuits.
/// 2. TARGET — call `Widget::handle` on `target_path.last()`. If it
///    returns `Handled`, dispatch ends.
/// 3. BUBBLE — call `Widget::handle` on each ancestor in
///    `target_path[..len-1].iter().rev()` (target's parent → root). First
///    `Handled` short-circuits.
///
/// **Return value:** [`EventResult::Handled`] iff some handler claimed
/// the event during one of the three phases; otherwise
/// [`EventResult::Ignored`].
///
/// **Empty `target_path`:** the [`crate::InterceptionStack`] is still
/// consulted — a registered global interceptor whose
/// [`crate::EventFilter`] matches gets first crack even when the event hits
/// no widget (no focus / spatial miss). If a matching interceptor returns
/// [`EventResult::Handled`] the dispatch returns `Handled`; otherwise (empty
/// stack, no match, or every match `Ignored`) it returns `Ignored` without
/// calling any three-phase handler.
///
/// **Stale id in path:** if `arena.get(id)` returns `None` for some hop
/// (widget removed mid-dispatch), that hop is treated as `Ignored` and
/// dispatch proceeds to the next phase / hop.
///
/// This function is `pub(crate)` — the runtime calls it.
/// User code does not call it.
///
/// **`bounds` (G12, `DESIGN_EVENT_SPACE.md`):** the committed [`WidgetBounds`]
/// sidecar, threaded to [`invoke_handle`] so it can fold the recipient's
/// sticky pin through the shared mapping snapshot into the per-recipient
/// spatial-pos rewrite. A recipient with no scroll/sticky ancestor sees a
/// zero delta and byte-identical window-space delivery, so passing an empty
/// `WidgetBounds` (the `test_support::dispatch` shim path) preserves the
/// legacy window-space contract for synthetic non-scrolled fixtures.
///
/// # Trace-event emission
///
/// - One parent span `event::dispatch` wraps the entire three-phase
/// - One parent span `event::dispatch` wraps the entire three-phase
///   walk. Attributes: `target_widget` (last id in `target_path`,
///   encoded as `u64` via `WidgetId::raw().get()`), `event_kind`
///   (`UiEvent` variant tag as `&'static str`).
/// - Three sequential sub-spans `event::dispatch::capture` /
///   `event::dispatch::target` / `event::dispatch::bubble` nest under
///   the parent span — one per phase that actually opens. A phase
///   short-circuited by an earlier `Handled` does not emit its
///   sub-span.
///
/// Empty `target_path` does NOT open the parent `event::dispatch` span —
/// the three-phase walk does no work, so emitting one would inflate counts
/// beyond the per-click invariant the ship-gates assert. The empty-path
/// interception consult
/// likewise runs WITHOUT opening `event::dispatch`; only a matching
/// interceptor's per-widget `widget::handle` span opens, exactly as a
/// matching interceptor on the non-empty path nests one under its parent
/// span. With no registered interceptors (the common case) the empty path
/// emits no span at all — byte-equivalent to the pre-fix behavior.
pub(crate) fn dispatch(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    target_path: &[WidgetId],
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
) -> EventResult {
    dispatch_with_consumer(arena, bounds, target_path, event, ctx).0
}

/// [`dispatch`] plus the identity of the widget that consumed the event —
/// `Some(id)` iff the result is `Handled` (the claiming interceptor, or the
/// capture/target/bubble hop that returned `Handled`). The scroll-gesture
/// LATCH in `Runtime` needs the consumer to pin a gesture to the viewport
/// that first moved on it; every other caller uses the [`dispatch`] wrapper
/// and is byte-identical to the pre-latch shape.
pub(crate) fn dispatch_with_consumer(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    target_path: &[WidgetId],
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
    // ZOMBIE-WIDGET DEFERRED-REMOVAL GUARD (Card A): `invoke_handle` treats any
    // recipient inside a pending-drop subtree as ALREADY REMOVED — a
    // deferred-removal zombie whose per-build `SignalScope` was disposed this
    // tick would otherwise panic in `Widget::handle`. w6-03a: the fact is the
    // arena's lifecycle state (`WidgetArena::in_dropping_subtree`), no longer a
    // set each caller rebuilds from the queue and threads down.
) -> (EventResult, Option<WidgetId>) {
    ctx.dispatch_target = target_path.last().copied();
    // Card `w3-05`: a SECONDARY click on a disabled subtree is not activation —
    // it re-targets the nearest ENABLED ancestor (its context menu), before
    // anything below is snapshotted for the original path.
    if let Some(i) = first_disabled_on(arena, target_path) {
        if i > 0 && disabled_gate(event) == DisabledGate::Retarget {
            return dispatch_with_consumer(arena, bounds, &target_path[..i], event, ctx);
        }
    }
    ctx.accepted_hold = None;
    // Consume this event's captured T5 input even when an interceptor handles it.
    let keyboard_activation = ctx.keyboard_activation.take();
    // One event uses one mapping generation even if an interceptor/capture
    // handler changes transforms or scroll offsets before later recipients run.
    let mappings = &snapshot_recipient_mappings(arena, bounds, target_path, event, ctx);
    let non_spatial = std::cell::OnceCell::new();
    let recipients = DispatchRecipients {
        non_spatial: &non_spatial,
        arena,
        mappings,
    };

    // Empty path → no widget to deliver to via the three-phase walk.
    // Spatial events that miss every widget hit this branch; non-spatial
    // events with no focused widget hit it too (the runtime resolves "no
    // focus" to an empty path on the way in).
    //
    // BUGFIX (card `dispatch-empty-path`, ARCH §5.5 / INV14): the
    // interception stack MUST be consulted EVEN ON AN EMPTY PATH. A global
    // interceptor (a modal / overlay / command-palette router registered via
    // `Runtime::register_interceptor` with `EventFilter::All`) is meant to
    // grab matching events regardless of focus / spatial hit — "first crack
    // at nothing" is still first crack. Pre-fix the `split_last()`
    // early-return below short-circuited to `Ignored` BEFORE the interception
    // consult further down, so a swallow-all interceptor never fired on an
    // unfocused key / background click. We therefore run the consult here,
    // before the early-return, when the path is empty.
    //
    // Span discipline (rustdoc invariant): an empty path emits NO
    // `event::dispatch` parent span — the per-click span-count ship-gates
    // depend on that. So the empty-path consult runs WITHOUT opening
    // `event::dispatch`; only `invoke_handle`'s per-widget `widget::handle`
    // span opens (and only when an interceptor's filter actually matches and
    // the widget resolves). When the stack is empty / no filter matches (the
    // overwhelmingly common case), `consult_interceptors` is a pure no-op and
    // this branch is byte-equivalent to the pre-fix `return Ignored`.
    let Some((target_id, ancestors)) = target_path.split_last() else {
        // Empty path emits NO `event::dispatch` parent span (span-count
        // discipline), so there is no parent scope to attach a
        // `event::dispatch.handled_by` companion to — an interceptor that
        // claims here is reported via the return value, but no companion is
        // emitted (there is no `event::dispatch` record for the pane to
        // hang it off). Absence == "nothing resolved a handled_by".
        return match consult_interceptors(&recipients, event, ctx) {
            Some((_, claimed_by)) => (EventResult::Handled, Some(claimed_by)),
            // No interceptor claimed the event (or the stack was empty) →
            // the original empty-path behavior: nothing to dispatch to.
            None => {
                apply_keyboard_activation(arena, keyboard_activation, ctx);
                (EventResult::Ignored, None)
            }
        };
    };

    // P1.5.2: parent `event::dispatch` span wrapping the three phases.
    // Attributes: target widget id + event-variant tag. P4.4.5 / F9:
    // `target` + `kind` are the §15.3:5919 contract spellings,
    // reconciled from the drifted `target_widget` / `event_kind`. The
    // dispatch PHASE is not a parent-span field: it is carried by the child
    // phase span NAMES (`event::dispatch::{capture,target,bubble}`) AND, per
    // audit 15B-1, as an explicit `phase` str field on each `widget::handle`
    // span nested beneath them. The winning handle is named post-walk by the
    // `event::dispatch.handled_by` companion (audit 15B-2), emitted below in
    // this parent-span scope on a `Handled` short-circuit.
    // P4.7.2: pointer dispatches additionally carry the click coordinate
    // (`pos_x` / `pos_y`, f64) so the §15.5 Hit-Test Replay pane answers
    // "where was the click", not just "hops=N". The §15.3 row declares
    // `kind` / `target` / `phase` only — `pos_x`/`pos_y` is the additive,
    // contract-blessed amendment ("adding sites is non-breaking",
    // §15.3 header), mirroring the f64-coordinate `ime::set_cursor_area`
    // row precedent. The two emit arms are split on `ui_event_pos` so each
    // is a SINGLE `span_enter!` call and the NON-POINTER path is
    // byte-identical to pre-card (same two-field span).
    //
    // §15.1 ~3ns no-subscriber budget is preserved BY CONSTRUCTION: the
    // entire field-list construction — including the `p.x`/`p.y` reads —
    // sits behind `if $crate::is_active()` inside `span_enter!`
    // (`openapp-trace/src/lib.rs:161`), so when no subscriber is installed
    // the position is never read and the cost is the single atomic
    // load+branch. `ui_event_pos` is a non-allocating `Copy`-returning
    // `match`, so even when subscribed the read is register-level.
    //
    // G12 (DESIGN_EVENT_SPACE.md §3): `pos_x`/`pos_y` here stay WINDOW-space.
    // They are read from the RAW inbound `event` — BEFORE `invoke_handle`'s
    // per-recipient rewrite into committed-bounds space — because this span
    // answers the §15.5 Hit-Test Replay question "where on the WINDOW was the
    // click", one value for the whole three-phase walk, independent of which
    // scrolled recipient each phase folds an offset for. The recipient-local
    // pos lives only inside each `widget::handle` call.
    let parent_span = match event.position() {
        Some(p) => openapp_trace::span_enter!(
            "event::dispatch",
            "target" => target_id.raw().get(),
            "kind" => event.kind(),
            "pos_x" => p.x,
            "pos_y" => p.y,
        ),
        None => openapp_trace::span_enter!(
            "event::dispatch",
            "target" => target_id.raw().get(),
            "kind" => event.kind(),
        ),
    };

    // INTERCEPTION CONSULT (ARCH §5.5 / INV14) — P4.11.13b. Before the
    // three-phase walk, consult the per-window `InterceptionStack` the
    // `EventCtx` carries, top-of-stack-first. For each entry whose
    // `EventFilter` matches this event, route the event to the registered
    // interceptor widget via the same `invoke_handle` primitive the phase
    // loops use. A matching interceptor that returns `Handled` consumes
    // the event (modal / popup global capture) and the three-phase walk is
    // skipped; `Ignored` falls through to the next interceptor and, if none
    // claim it, on to the normal CAPTURE/TARGET/BUBBLE dispatch.
    //
    // Empty stack / no filter match is a no-op (the loop body never runs),
    // so the existing three-phase / empty-stack behavior is unchanged. The
    // runtime-owned early-return ladder (menu accelerators, popup/dialog
    // stacks, find-bar chords and Esc, Tab, IME, file-drop) already ran in
    // `dispatch_event_inner` BEFORE this
    // call site, so framework chrome retains top precedence: ladder → user
    // interceptors → three-phase.
    //
    // The consult shares the `consult_interceptors` helper with the empty-path
    // branch above (so both paths route identically). On the non-empty path it
    // runs INSIDE the live `event::dispatch` parent span, so a matching
    // interceptor's `widget::handle` span nests under `event::dispatch` exactly
    // as before the helper extraction.
    if let Some((handle_span, claimed_by)) = consult_interceptors(&recipients, event, ctx) {
        // §15.3 (audit 15B-2) — name the winning interceptor handle in the
        // `event::dispatch.handled_by` companion. No child phase span is
        // open here, so `current_parent()` is `event::dispatch` — the
        // companion hangs directly off the parent span. `is_active()`-gated;
        // nil cost without a subscriber.
        trace_handled_by(arena, handle_span, claimed_by);
        openapp_trace::span_exit!(parent_span);
        return (EventResult::Handled, Some(claimed_by));
    }
    // No interceptor claimed it → fall through to the three-phase walk.
    apply_keyboard_activation(arena, keyboard_activation, ctx);

    // Disabled receivers ignore activation. Enabled ancestors still receive
    // capture/bubble, so an ignored child release can activate its composite.
    // Interceptors above retain their global pre-emption contract; secondary
    // clicks retain nearest-enabled-ancestor retargeting.
    if let Some(i) = first_disabled_on(arena, target_path) {
        if disabled_gate(event) != DisabledGate::Pass {
            openapp_trace::event!(
                "event::dispatch.disabled_ignored",
                "disabled_root" => target_path[i].raw().get(),
            );
        }
    }

    // Explicit capture runs root-first for every event class. Ordinary
    // handlers get target/bubble delivery only; no event-class exceptions.
    let capture_span = openapp_trace::span_enter!("event::dispatch::capture");
    for &ancestor_id in ancestors.iter() {
        let (res, handle_span) = invoke_capture(&recipients, ancestor_id, event, ctx);
        if res == EventResult::Handled {
            openapp_trace::span_exit!(capture_span);
            // Emit the handled_by companion AFTER exiting the phase span so
            // `current_parent()` is `event::dispatch` (not
            // `event::dispatch::capture`) — the companion hangs off the
            // parent, matching where the consumer walks (audit 15B-2).
            trace_handled_by(arena, handle_span, ancestor_id);
            openapp_trace::span_exit!(parent_span);
            return (EventResult::Handled, Some(ancestor_id));
        }
    }
    openapp_trace::span_exit!(capture_span);

    // TARGET phase: the innermost widget receives the event. If it
    // claims it, dispatch ends; otherwise we continue to the BUBBLE
    // phase. ARCH §5.6 illustrates exactly this: Button.event(...) →
    // Handled, BUBBLE skipped.
    let target_span = openapp_trace::span_enter!("event::dispatch::target");
    let (target_res, target_handle) = invoke_handle(&recipients, *target_id, event, ctx, "target");
    if target_res == EventResult::Handled {
        openapp_trace::span_exit!(target_span);
        trace_handled_by(arena, target_handle, *target_id);
        openapp_trace::span_exit!(parent_span);
        return (EventResult::Handled, Some(*target_id));
    }
    openapp_trace::span_exit!(target_span);

    // BUBBLE phase: target's parent → root, leaf-first. The reversal
    // direction is load-bearing — PLAN §8.2 widget #1 asserts the order
    // ["outer", "inner", "button", "inner", "outer"] which requires
    // `ancestors.iter().rev()` (not `ancestors.iter()` again).
    let bubble_span = openapp_trace::span_enter!("event::dispatch::bubble");
    for (index, &ancestor_id) in ancestors.iter().enumerate().rev() {
        let (res, handle_span) =
            invoke_bubble(&recipients, ancestor_id, target_path[index + 1], event, ctx);
        if res == EventResult::Handled {
            openapp_trace::span_exit!(bubble_span);
            trace_handled_by(arena, handle_span, ancestor_id);
            openapp_trace::span_exit!(parent_span);
            return (EventResult::Handled, Some(ancestor_id));
        }
    }
    openapp_trace::span_exit!(bubble_span);

    openapp_trace::span_exit!(parent_span);
    (EventResult::Ignored, None)
}

type RecipientMappings = HashMap<WidgetId, crate::hit_test::RecipientMapping>;

/// Stable recipient lookups shared by interception and all dispatch phases.
/// Mappings are snapshotted before the first handler can change geometry.
struct DispatchRecipients<'a> {
    arena: &'a WidgetArena,
    mappings: &'a RecipientMappings,
    non_spatial: &'a std::cell::OnceCell<UiEvent<openapp_geo::space::Committed>>,
}

/// Snapshot recipient geometry before any handler runs, including
/// interceptors outside the hit path and captured targets outside their bounds.
fn snapshot_recipient_mappings(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    target_path: &[WidgetId],
    event: &UiEvent,
    ctx: &EventCtx<'_>,
) -> RecipientMappings {
    let mut mappings = HashMap::new();
    let interceptors = ctx
        .interception
        .entries_top_first()
        .filter(|entry| entry.filter.matches(event))
        .map(|entry| entry.widget);
    for id in target_path.iter().copied().chain(interceptors) {
        if mappings.contains_key(&id) || arena.in_dropping_subtree(id) || arena.get(id).is_none() {
            continue;
        }
        // Missing bounds retain the existing synthetic dispatch behavior: the
        // shared mapper's transform-free root mapping is identity in that case.
        if let Some(mapping) = crate::hit_test::recipient_mapping(arena, bounds, id) {
            mappings.insert(id, mapping);
        }
    }
    mappings
}

/// INTERCEPTION CONSULT.
///
/// Consult the per-window `InterceptionStack` the `EventCtx` carries,
/// top-of-stack-first. For each entry whose `EventFilter` matches `event`,
/// route the event to the registered interceptor widget via the same
/// `invoke_handle` primitive the phase loops use. A matching interceptor that
/// returns `Handled` consumes the event (modal / popup / global router
/// capture) and the caller skips the three-phase walk; `Ignored` falls through
/// to the next interceptor.
///
/// Returns:
/// - `Some((handle_span, widget_id))` — an interceptor matched AND claimed
///   the event. `handle_span` is the `SpanId` of the interceptor's
///   `widget::handle` span, so the caller can name it in the
///   `event::dispatch.handled_by` companion;
///   `widget_id` is the claiming interceptor (the dispatch consumer the
///   scroll-gesture latch pins to). The caller returns `Handled`
///   immediately.
/// - `None` — no interceptor matched-and-claimed (empty stack, no filter
///   match, or every match returned `Ignored`). The caller proceeds to its
///   normal path (three-phase walk on a non-empty path; `Ignored` on an empty
///   path).
///
/// Empty stack / no filter match is a pure no-op (the loop body never runs),
/// so a dispatch with no registered interceptors is byte-equivalent to the
/// pre-extraction behavior. The runtime-owned early-return ladder (menu
/// accelerators, popup/dialog stacks, find-bar chords and Esc, Tab, IME,
/// file-drop) already ran in `dispatch_event_inner`
/// BEFORE this call site, so framework chrome retains top precedence: ladder →
/// user interceptors → three-phase.
///
/// `entry.widget` is the registering widget's `WidgetId`; collected up front
/// because `invoke_handle` borrows `ctx` mutably and the `entries_top_first()`
/// iterator borrows `ctx.interception` immutably — the two borrows cannot
/// overlap.
fn consult_interceptors(
    recipients: &DispatchRecipients<'_>,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
) -> Option<(SpanId, WidgetId)> {
    let intercept_targets: Vec<WidgetId> = ctx
        .interception
        .entries_top_first()
        .filter(|entry| entry.matches(event))
        .map(|entry| entry.widget)
        .collect();
    for widget_id in intercept_targets {
        // All priorities use this one ordinary per-widget dispatch primitive.
        let (res, handle_span) = invoke_handle(recipients, widget_id, event, ctx, "intercept");
        if res == EventResult::Handled {
            return Some((handle_span, widget_id));
        }
        // Ignored continues through this same stack, then the normal path.
    }
    None
}

fn apply_keyboard_activation(
    arena: &WidgetArena,
    activation: Option<crate::event::KeyboardActivation>,
    ctx: &mut EventCtx<'_>,
) {
    let Some(activation) = activation else {
        return;
    };
    // Do not re-read focus or activates_on_space_enter here: an Ignored
    // interceptor may have changed them. T5's original decision is authoritative.
    if arena.set_pseudo_state_bit(activation.target, crate::pseudo::PRESSED, true) {
        crate::Runtime::mark_paint_dirty_in(arena, activation.window, activation.target);
    }
    ctx.effects.keyboard_activation_target = Some(activation.target);
}

/// Reconstruct an event in the same space with a replacement position.
/// Every non-position payload is preserved; cross-space callers use the private
/// reconstruction only alongside their actual Frame/recipient conversion.
#[cfg(test)]
pub(crate) fn ui_event_with_pos<S>(
    event: &UiEvent<S>,
    pos: openapp_geo::space::Point<S>,
) -> UiEvent<S> {
    crate::event_projection::map_positions(event, |_| pos)
}

/// Map an [`EventResult`] to a stable `&'static str` for the
/// `widget::handle.result` companion event. The
/// values ARE the real variant names; `"Handled"` in particular is the
/// token the DevTools Hit-Test Replay consumer keys
/// on. `EventResult` is a closed enum (no `#[non_exhaustive]` — see
/// `openapp-platform/src/event.rs`), so this match is exhaustive without a
/// wildcard: a future variant is a compile error here, by design.
/// The `event::dispatch.handled_by` companion: names
/// the winning `widget::handle` span (`handled_by`) AND the widget that claimed
/// the event — its id, type and accessible name — so a trace reader (the
/// DevTools Event Log) can say "claimed by Button "Save"" without
/// resolving span ids. Emitted where the caller's `current_parent()` is the
/// `event::dispatch` span. The name is read only while a subscriber is
/// installed (`is_active()`), so a trace-less dispatch pays one branch.
fn trace_handled_by(arena: &WidgetArena, handle_span: openapp_trace::SpanId, claimed: WidgetId) {
    if !openapp_trace::is_active() {
        return;
    }
    let widget = arena.get(claimed);
    let label = widget
        .and_then(|w| w.accessibility())
        .and_then(|node| node.name)
        .unwrap_or_default();
    openapp_trace::event!(
        "event::dispatch.handled_by",
        "handled_by" => handle_span.as_u64(),
        "widget" => claimed.raw().get(),
        "type_name" => widget.map_or("", |w| w.type_name()),
        "label" => label.as_str(),
    );
}

fn result_str(r: EventResult) -> &'static str {
    match r {
        EventResult::Handled => "Handled",
        EventResult::Ignored => "Ignored",
    }
}

/// Resolve `id` in the arena and call its `Widget::handle`, opening
/// one `widget::handle` span around the call. Returns the `EventResult`
/// AND the span's [`SpanId`] so the caller can name the winning handle in
/// the `event::dispatch.handled_by` companion on a `Handled` short-circuit.
///
/// If the id no longer resolves (widget was removed mid-dispatch), this
/// returns `EventResult::Ignored` (and the inactive-span placeholder id —
/// no span was opened, and an `Ignored` result is never named as a winner)
/// so the caller's phase-loop proceeds to the next hop. This mirrors the
/// "removed-mid-dispatch is benign" contract
/// — dispatch is a `&WidgetArena` borrow, so concurrent removal cannot
/// happen at runtime, but the caller's `target_path` may be a stale
/// snapshot from hit-test.
///
/// # Spatial delivery
///
/// The dispatch-start snapshot maps window points into each recipient's
/// committed-bounds coordinate space. It includes transforms, scrolling, sticky
/// placement and independent overlay roots. Capture, target, bubble and matching
/// interceptors reuse that snapshot even if a preceding handler changes state.
/// `EventCtx::to_window` receives the paired forward mapping. Non-spatial events
/// and identity mappings keep the borrowed event unchanged.
fn invoke_handle(
    recipients: &DispatchRecipients<'_>,
    id: WidgetId,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
    phase: &'static str,
) -> (EventResult, SpanId) {
    invoke_handle_from(recipients, id, event, ctx, phase, None)
}

fn invoke_capture(
    recipients: &DispatchRecipients<'_>,
    id: WidgetId,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
) -> (EventResult, SpanId) {
    invoke_recipient(recipients, id, event, ctx, "capture", None, Widget::capture)
}

fn invoke_bubble(
    recipients: &DispatchRecipients<'_>,
    id: WidgetId,
    child: WidgetId,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
) -> (EventResult, SpanId) {
    invoke_handle_from(recipients, id, event, ctx, "bubble", Some(child))
}

fn invoke_handle_from(
    recipients: &DispatchRecipients<'_>,
    id: WidgetId,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
    phase: &'static str,
    child: Option<WidgetId>,
) -> (EventResult, SpanId) {
    // w5-14a — a declared scroll viewport gets the wheel its own `handle` left
    // unhandled: the runtime applies it (the one wheel mechanism). Capture invokes only the explicit hook, so this runs in target → bubble order — a nested
    // viewport before its ancestors — and on a latched delivery the path is
    // the latched node alone.
    // w7-15a — the keys likewise: a `keyboard()` viewport scrolls on the key
    // its own `handle` (and the path below it) left unhandled.
    let viewport = match event {
        UiEvent::Scroll { .. } | UiEvent::KeyDown { .. } => {
            recipients.arena.scroll_viewport_for(id)
        }
        _ => None,
    };
    invoke_recipient(
        recipients,
        id,
        event,
        ctx,
        phase,
        child,
        |widget, ctx, event| {
            let result = Widget::handle(widget, ctx, event);
            match (result, &viewport, event) {
                (
                    EventResult::Ignored,
                    Some(viewport),
                    UiEvent::Scroll {
                        delta_x, delta_y, ..
                    },
                ) => {
                    // U4-9: a vertical column must not re-arm on a horizontal
                    // wheel that its enclosing horizontal viewport can consume.
                    // Preserve standalone zero-effective re-arm and gesture latch.
                    let mut ancestor = recipients.arena.parent_of(id);
                    let mut other_axis_owner = false;
                    if !ctx.scroll_latched_delivery
                        && viewport.chains_other_wheel_axes(*delta_x, *delta_y)
                    {
                        while let Some(parent) = ancestor {
                            if recipients
                                .arena
                                .scroll_viewport_for(parent)
                                .is_some_and(|outer| outer.accepts_wheel_axes(*delta_x, *delta_y))
                            {
                                other_axis_owner = true;
                                break;
                            }
                            ancestor = recipients.arena.parent_of(parent);
                        }
                    }
                    if other_axis_owner {
                        EventResult::Ignored
                    } else {
                        viewport.apply_wheel(*delta_x, *delta_y, ctx.direction())
                    }
                }
                (EventResult::Ignored, Some(viewport), UiEvent::KeyDown { key, .. }) => {
                    viewport.apply_key(widget, key)
                }
                _ => result,
            }
        },
    )
}

/// Direct model delivery shares recipient setup and the deferred-removal guard.
/// An already-authorized composition settle cannot be intercepted by an ancestor.
pub(crate) fn apply_ime_document_edit(
    arena: &WidgetArena,
    id: WidgetId,
    ctx: &mut EventCtx<'_>,
    edit: crate::ImeDocumentEdit<'_>,
) -> crate::ImeEditOutcome {
    let mappings = std::collections::HashMap::new();
    let non_spatial = std::cell::OnceCell::new();
    let recipients = DispatchRecipients {
        arena,
        mappings: &mappings,
        non_spatial: &non_spatial,
    };
    // Establish only the recipient scope; the actual operation stays typed.
    let event = UiEvent::ImeCommit {
        text: String::new(),
    };
    let outcome = std::cell::Cell::new(crate::ImeEditOutcome::Missing);
    invoke_recipient(
        &recipients,
        id,
        &event,
        ctx,
        "ime-model",
        None,
        |widget, ctx, _| {
            if let Some(adapter) = arena.ime_document_for(id) {
                outcome.set(adapter.apply(widget, ctx, edit));
            }
            if outcome.get() == crate::ImeEditOutcome::Applied {
                EventResult::Handled
            } else {
                EventResult::Ignored
            }
        },
    );
    outcome.get()
}

/// Model completion notifications use the same live-recipient scope as edits.
/// They bypass ancestor interception because the model operation already ran.
pub(crate) fn notify_ime_model(
    arena: &WidgetArena,
    id: WidgetId,
    ctx: &mut EventCtx<'_>,
    event: &UiEvent,
) {
    let mappings = std::collections::HashMap::new();
    let non_spatial = std::cell::OnceCell::new();
    let recipients = DispatchRecipients {
        arena,
        mappings: &mappings,
        non_spatial: &non_spatial,
    };
    invoke_recipient(
        &recipients,
        id,
        event,
        ctx,
        "ime-model-notification",
        None,
        Widget::handle,
    );
}

/// AX is non-spatial model delivery through the same live-recipient scope as
/// IME. The sentinel is used only to establish that scope; no widget event
/// handler is called and no pointer event is synthesized.
pub(crate) fn apply_ax_action(
    arena: &WidgetArena,
    id: WidgetId,
    target: crate::AxActionTarget,
    disabled: bool,
    request: crate::ax_actions::AxActionDispatch,
    ctx: &mut EventCtx<'_>,
) -> bool {
    let mappings = std::collections::HashMap::new();
    let non_spatial = std::cell::OnceCell::new();
    let recipients = DispatchRecipients {
        arena,
        mappings: &mappings,
        non_spatial: &non_spatial,
    };
    let event = UiEvent::ImeCommit {
        text: String::new(),
    };
    let (result, _) = invoke_recipient(
        &recipients,
        id,
        &event,
        ctx,
        "accessibility",
        None,
        |_, ctx, _| {
            if crate::ax_actions::for_widget(arena, id, target, disabled).dispatch(request, ctx) {
                EventResult::Handled
            } else {
                EventResult::Ignored
            }
        },
    );
    result == EventResult::Handled
}

fn invoke_recipient(
    recipients: &DispatchRecipients<'_>,
    id: WidgetId,
    event: &UiEvent,
    ctx: &mut EventCtx<'_>,
    phase: &'static str,
    child: Option<WidgetId>,
    apply: impl Fn(
        &dyn Widget,
        &mut EventCtx<'_>,
        &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult,
) -> (EventResult, SpanId) {
    let DispatchRecipients {
        non_spatial,
        arena,
        mappings,
    } = *recipients;
    match arena.get(id) {
        Some(widget) => {
            // ZOMBIE-WIDGET DEFERRED-REMOVAL GUARD (Card A). `arena.get(id)`
            // resolving `Some` is NOT proof the widget is live: a reactive
            // rebuild (`Dynamic`/`ForEach`/`CrossFade`) disposes the outgoing
            // subtree's per-build `SignalScope` SYNCHRONOUSLY this tick, but the
            // arena slot is removed only at the top of the NEXT tick's drain. In
            // between, the slot is a ZOMBIE — walkable, but any `Signal::*` touch
            // inside its `Widget::handle` panics via `Graph::dropped_signal_panic`.
            //
            // This chokepoint is reached through a STALE ID LIST (the focus-drain
            // `redispatch_focus_event`'s `target_path = vec![handle.id()]`, a
            // pointer-capture redirect chain, an interceptor registration) — NOT
            // `children()`, which the atomic flip already scrubs of zombies. So a
            // dead id can still arrive here. Treat any recipient inside a
            // pending-drop subtree EXACTLY like an already-removed id: return the
            // SAME `(Ignored, __inactive_span_id())` the `None` arm returns — no
            // `Widget::handle` call, no `widget::handle` span for a corpse. One
            // guard covers all callers: the three phases AND the interceptor
            // consult all funnel through here. The path-building BEFORE this call
            // is read-only (safe); the guard sits exactly at the handle call.
            //
            // Steady state (no pending drop) answers without a walk; a pending
            // drop pays one memoised ancestry resolution (w6-03a).
            if arena.in_dropping_subtree(id) {
                return (EventResult::Ignored, openapp_trace::__inactive_span_id());
            }
            if matches!(phase, "capture" | "target" | "bubble")
                && disabled_gate(event) != DisabledGate::Pass
                && arena.pseudo_state_bits(id) & crate::arena::pseudo::DISABLED != 0
            {
                return (EventResult::Ignored, openapp_trace::__inactive_span_id());
            }
            // **P4.4.4 (F7 producer half) — per-widget `widget::handle`
            // span.** ARCH §15.3:5920 declares one `widget::handle` span
            // per `Widget::handle` invocation; the Hit-Test Replay
            // pane walks the parent chain of these spans by NAME
            // (`panes.rs`, `n == "widget::handle"`) to build a click's
            // propagation path. This span opens INSIDE the live
            // `event::dispatch::{capture,target,bubble}` sub-span (the
            // `span_enter!` macro auto-captures the current parent —
            // `openapp-trace/src/lib.rs`), so a parent-chain walk rooted at
            // the `event::dispatch` record collects these spans ordered
            // root→leaf.
            //
            // Fields (§15.3:5920, reconciled P4.4.5 / F9 + audit 15B-1):
            // `widget` (the target's `WidgetId::raw().get()` u64) +
            // `type_name` (`Widget::type_name()`) + **`phase`** (the
            // dispatch phase this handle ran in — "capture"/"target"/
            // "bubble"/"intercept"; 15B-1). The `phase` is a `&'static str`
            // threaded from the walk, so it rides the hot-path short-circuit
            // for free.
            //
            // **Audit 15B-2 — the `result` companion.** `EventResult` is
            // not known until AFTER `Widget::handle` returns, and
            // `span_exit!` carries no fields (only `SpanExit { id,
            // duration_ns }`). Per the owner "more data > less data"
            // principle we emit it as a POST-HOC companion event INSIDE the
            // span, before the exit — mirroring `signal::flush.counts`
            // (`openapp-signals/src/runtime.rs`). Its parent is this
            // `widget::handle` span; DevTools joins on that parentage.
            //
            // Hot-path budget (§15.1, ARCH:5622): when no subscriber is
            // installed every macro short-circuits on a single
            // `is_active()` atomic-load-plus-branch; `id.raw().get()` is a
            // `NonZeroU64` read, `widget.type_name()` a `&'static str`
            // return, `phase` a `&'static str`, and `result_str` a
            // register-level match — all ride the short-circuit and cost
            // nothing when no subscriber is installed.
            let handle_span = openapp_trace::span_enter!(
                "widget::handle",
                "widget" => id.raw().get(),
                "type_name" => widget.type_name(),
                "phase" => phase,
            );
            // Auto-anchor source: expose THIS recipient's id to `handle` so a
            // `ctx.mount_popup` of a directional popup defaults its
            // `anchor_target` to the mounting widget (see
            // `EventCtx::recipient_id`). Set for BOTH the spatial and
            // non-spatial (keyboard-open) branches, so restore is paired below.
            let prev_recipient = ctx.recipient_id;
            ctx.recipient_id = Some(id);
            let members = if matches!(event, UiEvent::KeyDown { .. })
                && widget
                    .roving_tab_stop(arena, None, &mut Vec::new())
                    .is_some()
            {
                crate::FocusManager::roving_members_in(arena, id)
            } else {
                Vec::new()
            };
            let previous_members = std::mem::replace(&mut ctx.roving_members, members);
            let previous_start_button = ctx.recipient_start_button;
            let previous_pending_hold = ctx.pending_hold.take();
            let previous_accepted_hold = ctx.accepted_hold.take();
            ctx.recipient_start_button = match event {
                UiEvent::MouseDown { button, .. } => Some(*button),
                _ => None,
            };

            // The owned event has a different type after this real crossing.
            // Preserve the pre-dispatch mapping snapshot even if a preceding
            // handler has dirtied the next mapping publication.
            // Keyboard/IME handlers can also anchor a popup from committed
            // geometry. Expose the same snapshot without rewriting their payload.
            let previous_disabled = std::mem::replace(
                &mut ctx.recipient_disabled,
                arena.pseudo_state_bits(id) & crate::arena::pseudo::DISABLED != 0,
            );
            let previous_window_delta = ctx.recipient_window_delta;
            let previous_window_map = ctx.recipient_window_map;
            if let Some(mapping) = mappings.get(&id) {
                ctx.recipient_window_delta = mapping.delta;
                ctx.recipient_window_map = mapping.window_map;
            }
            let result = match event.position() {
                Some(_) => {
                    let mapping = mappings
                        .get(&id)
                        .expect("live spatial recipients are mapped before dispatch");
                    let prev_delta = ctx.recipient_window_delta;
                    let prev_map = ctx.recipient_window_map;
                    ctx.recipient_window_delta = mapping.delta;
                    ctx.recipient_window_map = mapping.window_map;
                    let translated = crate::event_projection::map_positions(event, |window| {
                        mapping.map_position(window)
                    });
                    let result =
                        ctx.with_bubbled_from(child, |ctx| apply(widget, ctx, &translated));
                    ctx.recipient_window_delta = prev_delta;
                    ctx.recipient_window_map = prev_map;
                    result
                }
                None => {
                    // Lazily reconstruct a nonspatial payload once per dispatch,
                    // then share that owned typed event across all recipients.
                    let translated = non_spatial.get_or_init(|| {
                        crate::event_projection::map_positions(
                            event,
                            |_| -> openapp_geo::space::Point<openapp_geo::space::Committed> {
                                unreachable!("positional UiEvent missing from ui_event_pos")
                            },
                        )
                    });
                    ctx.with_bubbled_from(child, |ctx| apply(widget, ctx, translated))
                }
            };
            ctx.recipient_disabled = previous_disabled;
            ctx.recipient_window_delta = previous_window_delta;
            ctx.recipient_window_map = previous_window_map;
            // Restore the prior recipient id (paired with the set above), so a
            // parent in the bubble phase never inherits a child's id as its
            // popup auto-anchor source.
            let requested_hold = ctx.pending_hold.take();
            ctx.accepted_hold = if result == EventResult::Handled {
                requested_hold.or(previous_accepted_hold)
            } else {
                previous_accepted_hold
            };
            ctx.pending_hold = previous_pending_hold;
            ctx.recipient_start_button = previous_start_button;
            ctx.recipient_id = prev_recipient;
            ctx.roving_members = previous_members;
            // §15.3 result companion (audit 15B-2) — post-hoc value; the
            // span exit carries no fields. Mirrors `signal::flush.counts`:
            // emitted INSIDE the span, BEFORE the exit, `is_active()`-gated.
            openapp_trace::event!(
                "widget::handle.result",
                "result" => result_str(result),
            );
            openapp_trace::span_exit!(handle_span);
            (result, handle_span)
        }
        // No widget resolved → no `Widget::handle` call → no span
        // (mirrors the empty-path "no span" discipline at the dispatch
        // entry). The placeholder span id is never named as a winner (the
        // result is `Ignored`), so it is inert.
        None => (EventResult::Ignored, openapp_trace::__inactive_span_id()),
    }
}

/// How an event meets a DISABLED node on its dispatch path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisabledGate {
    /// Delivered as usual (pointer motion, wheel, gestures, hover drags,
    /// focus / resize bookkeeping).
    Pass,
    /// Activation: ignored by disabled receivers, eligible for enabled ancestors.
    Ignore,
    /// A secondary click: re-targeted to the nearest enabled ancestor.
    Retarget,
}

fn disabled_gate(event: &UiEvent) -> DisabledGate {
    match event {
        UiEvent::MouseDown {
            button: MouseButton::Right,
            ..
        }
        | UiEvent::MouseUp {
            button: MouseButton::Right,
            ..
        } => DisabledGate::Retarget,
        UiEvent::MouseDown { .. }
        | UiEvent::MouseUp { .. }
        | UiEvent::KeyDown { .. }
        | UiEvent::KeyUp { .. }
        | UiEvent::TextInput { .. }
        | UiEvent::ImeComposition { .. }
        | UiEvent::ImeCommit { .. }
        | UiEvent::FileDrop { .. }
        | UiEvent::InternalDrop { .. } => DisabledGate::Ignore,
        _ => DisabledGate::Pass,
    }
}

/// The index of the TOPMOST disabled node on a root→target path — the root of
/// the disabled subtree the event is headed into (the runtime's DISABLED bit is
/// own OR inherited, so every node below it is disabled too).
fn first_disabled_on(arena: &WidgetArena, path: &[WidgetId]) -> Option<usize> {
    path.iter()
        .position(|id| arena.pseudo_state_bits(*id) & crate::arena::pseudo::DISABLED != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_signals::SignalScope;

    /// Empty `target_path` returns `Ignored` without exploding even
    /// when the arena is empty. The dispatcher short-circuits on the
    /// pre-loop split before reading `ctx`.
    ///
    /// This body is routed through the
    /// `runtime::tests::on_main` singleton-worker harness: the inline
    /// IME-dispatcher tests in `runtime::tests` also touch signals and
    /// would race with this test for "first signal-runtime touch"
    /// thread ownership without the shared singleton-worker. The
    /// integration tests in `tests/dispatch_three_phase.rs` likewise
    /// route through a singleton-worker thread.
    #[test]
    fn empty_target_path_returns_ignored() {
        crate::runtime::tests_support::on_main(|| {
            let arena = WidgetArena::new();
            let bounds = WidgetBounds::new();
            let scope = SignalScope::new();
            let mut interception = crate::interception::InterceptionStack::new();
            let mut focus_request = crate::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

            let event = UiEvent::MouseLeave;
            let result = dispatch(&arena, &bounds, &[], &event, &mut ctx);
            assert_eq!(result, EventResult::Ignored);
        });
    }

    /// The trackpad gesture variants (`Magnify`/`Rotate`) classify as spatial
    /// pointer events in BOTH hand-maintained `_`-defaulted classifiers here —
    /// `ui_event_pos` (the Hit-Test-Replay `pos_x`/`pos_y` producer) and
    /// `ui_event_kind_str` (the DevTools event-log kind). The compiler cannot
    /// catch a dropped arm (both default via `_`), so this pins them: a future
    /// refactor that loses an arm fails here instead of silently emitting no
    /// position / "UiEvent" for a pinch or rotation. Pure-fn test — no runtime.
    #[test]
    fn gesture_variants_classify_as_spatial_with_kind_strings() {
        use openapp_geo::Point;
        use openapp_platform::Modifiers;
        let pos = Point::new(7.0, 11.0);
        let magnify = UiEvent::Magnify {
            pos,
            delta: 0.1,
            modifiers: Modifiers::NONE,
        };
        let rotate = UiEvent::Rotate {
            pos,
            delta: 0.1,
            modifiers: Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        };
        assert_eq!(magnify.position(), Some(pos));
        assert_eq!(rotate.position(), Some(pos));
        assert_eq!(magnify.kind(), "magnify");
        assert_eq!(rotate.kind(), "rotate");
    }

    // ── G12 W7 (unit): `ui_event_with_pos` parity + `to_window` round-trip ──

    /// Every positional payload participates in a typed coordinate crossing.
    /// Raw file/drop routing remains Window, but a typed reconstructed event
    /// cannot silently retain a position from its source space.
    #[test]
    fn ui_event_with_pos_parity_with_event_position() {
        use openapp_geo::{Point, Size, WidgetId};
        use openapp_platform::{Key, Modifiers, MouseButton};
        use std::{any::TypeId, num::NonZeroU64, path::PathBuf};
        let orig = Point::new(3.0, 5.0);
        let newp = Point::new(41.0, 97.0);
        let source = WidgetId::from_raw(NonZeroU64::new(7).unwrap());
        let payload_type_id = TypeId::of::<u8>();
        let spatial = [
            openapp_platform::input_recipe::MouseDown {
                pos: orig,
                button: MouseButton::Right,
                modifiers: Modifiers::NONE,
                click_count: 2,
            }
            .build(),
            openapp_platform::input_recipe::MouseUp {
                pos: orig,
                button: MouseButton::Middle,
                modifiers: Modifiers::NONE,
            }
            .build(),
            openapp_platform::input_recipe::MouseMove {
                pos: orig,
                modifiers: Modifiers::NONE,
            }
            .build(),
            UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: orig,
                delta_x: 1.5,
                delta_y: -2.5,
                modifiers: Modifiers::NONE,
            },
            UiEvent::Magnify {
                pos: orig,
                delta: 0.25,
                modifiers: Modifiers::NONE,
            },
            UiEvent::Rotate {
                pos: orig,
                delta: -0.5,
                modifiers: Modifiers::NONE,
                phase: openapp_platform::ScrollPhase::Moved,
            },
            UiEvent::FileHovered {
                paths: vec![PathBuf::from("hover.txt")],
                pos: orig,
            },
            UiEvent::FileDrop {
                paths: vec![PathBuf::from("drop.txt")],
                pos: orig,
            },
            UiEvent::InternalDragStarted {
                source,
                payload_type_id,
                pos: orig,
            },
            UiEvent::InternalDragOver {
                payload_type_id,
                pos: orig,
            },
            UiEvent::InternalDrop {
                source,
                payload_type_id,
                pos: orig,
            },
        ];
        assert_eq!(spatial.len(), 11);
        for event in &spatial {
            assert_eq!(
                event.position(),
                Some(orig),
                "{} must expose its typed position",
                event.kind()
            );
            let rewritten = ui_event_with_pos(event, newp);
            assert_eq!(
                rewritten.position(),
                Some(newp),
                "{} must use the new position",
                event.kind()
            );
            assert_eq!(rewritten.kind(), event.kind());
            let restored = ui_event_with_pos(&rewritten, orig);
            assert_eq!(
                format!("{restored:?}"),
                format!("{event:?}"),
                "every non-position payload survives the crossing"
            );
        }
        match ui_event_with_pos(&spatial[0], newp) {
            UiEvent::MouseDown {
                button,
                click_count,
                ..
            } => {
                assert_eq!(button, MouseButton::Right);
                assert_eq!(click_count, 2);
            }
            other => panic!("expected MouseDown, got {other:?}"),
        }
        match ui_event_with_pos(&spatial[3], newp) {
            UiEvent::Scroll {
                delta_x, delta_y, ..
            } => {
                assert_eq!(delta_x, 1.5);
                assert_eq!(delta_y, -2.5);
            }
            other => panic!("expected Scroll, got {other:?}"),
        }
        let non_spatial: [UiEvent; 14] = [
            UiEvent::MouseEnter,
            UiEvent::MouseLeave,
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("ß".into()),
                modifiers: Modifiers::NONE,
                repeat: true,
            }
            .build(),
            openapp_platform::input_recipe::KeyUp {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
            }
            .build(),
            openapp_platform::input_recipe::TextInput { text: "é".into() }.build(),
            UiEvent::ImeComposition {
                preedit: "候補".into(),
                cursor: Some((0, 3)),
            },
            UiEvent::ImeCommit {
                text: "確定".into(),
            },
            UiEvent::ImeCompositionTruncated {
                original_len: 1_048_590,
                truncated_len: 1_048_576,
            },
            UiEvent::ImeDisabled,
            UiEvent::Resize {
                new_size: Size {
                    width: 71.0,
                    height: 83.0,
                },
            },
            UiEvent::FocusGained,
            UiEvent::FocusLost,
            UiEvent::FileHoveredCancelled,
            UiEvent::InternalDragCancelled,
        ];
        for event in &non_spatial {
            assert_eq!(event.position(), None);
            let rewritten = ui_event_with_pos(event, newp);
            assert_eq!(rewritten.position(), None);
            assert_eq!(
                format!("{rewritten:?}"),
                format!("{event:?}"),
                "nonspatial payloads remain unchanged"
            );
        }
    }

    /// **W7 round-trip pin.** `EventCtx::to_window` inverts the per-recipient
    /// delta the dispatcher installs: for the forward map `pos' = w + delta`
    /// (`w` the original window pos), `to_window(pos') == w`. Checked across a
    /// scroll-only delta, a scroll+pin delta, and the identity (zero) delta.
    #[test]
    fn to_window_round_trips_recipient_delta() {
        use openapp_geo::Point;
        crate::runtime::tests_support::on_main(|| {
            let scope = SignalScope::new();
            let mut interception = crate::interception::InterceptionStack::new();
            let mut focus_request = crate::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

            let cases = [
                Point::new(0.0, 0.0),   // identity
                Point::new(0.0, 60.0),  // vertical scroll offset
                Point::new(12.0, 34.0), // both axes (nested / horizontal)
                Point::new(0.0, -20.0), // off − pin_y can be negative
            ];
            let window_points = [Point::new(5.0, 7.0), Point::new(100.0, 250.0)];
            for delta in cases {
                ctx.recipient_window_delta = delta;
                for w in window_points {
                    // Forward map (what invoke_handle delivers): pos' = w + delta.
                    let delivered = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                        w.x + delta.x,
                        w.y + delta.y,
                    );
                    let back = ctx.to_window(delivered);
                    assert!(
                        (back.x - w.x).abs() < 1e-6 && (back.y - w.y).abs() < 1e-6,
                        "W7 round-trip: to_window(pos') must equal the original window \
                         pos {w:?} for delta {delta:?}; got {back:?}",
                    );
                }
            }
        });
    }

    // ── Transform-aware per-recipient pos delivery (the transform tree's
    //    dispatch leg — completes the T-1..T-5 campaign). ──
    //
    // Contract under test: the spatial `pos` handed to `Widget::handle` is in
    // the recipient's COMMITTED-BOUNDS space. Under a transformed ancestor
    // that space is reached by the SAME descent hit-test walks — per ancestor
    // in root→recipient order, `p := E⁻¹·p` then `p += off` — i.e. the
    // delivered pos is `M⁻¹·p_window` where `M` is the tree-order product
    // `accumulated_paint_transform_for` composes (each ancestor's
    // `E = Tr(o)·T·Tr(−o)` interleaved with its `Tr(−off)`).
    // `EventCtx::to_window` must apply the exact forward map `M` back.
    //
    // The fixtures compute expected points via the Affine API (never
    // hand-baked constants), mirroring the transform witnesses in
    // `hit_test.rs` and the T-5 consistency seam. The target path is
    // resolved by the REAL `crate::hit_test::hit_test`, so these pin the
    // full pipeline: transformed hit resolution → dispatch delivery.

    use openapp_geo::space::{Committed, Point, Rect, Window};
    use openapp_geo::Affine;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Per-recipient record: (recipient id, delivered pos, to_window(pos)).
    type DeliveryLog = Rc<
        RefCell<
            Vec<(
                WidgetId,
                openapp_geo::space::Point<openapp_geo::space::Committed>,
                Point,
            )>,
        >,
    >;

    /// Recording fixture: children by id (arena set up children-first, the
    /// `hit_test.rs` fixture pattern), optional declared transform (applies
    /// to CHILDREN, anchored at own committed origin) and scroll offset.
    /// `handle` records the delivered pos + its `to_window` round-trip under
    /// the recipient id the dispatcher installed, then returns `Ignored` so
    /// the bubble keeps walking and ancestors record too.
    struct XfRecorder {
        children: Vec<WidgetId>,
        transform: Affine,
        scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
        log: DeliveryLog,
    }

    impl crate::widget::Renderable for XfRecorder {
        fn paint(
            &self,
            _ctx: &mut crate::paint::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for XfRecorder {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.children.iter().copied());
        }

        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new()
                .transform({
                    let input_transform = self.transform;
                    crate::MappingValue::computed(move |_bounds| input_transform)
                })
                .child_scroll({
                    let input_scroll = self.scroll;
                    crate::MappingValue::computed(move |_bounds| input_scroll)
                })
        }

        fn handle(
            &self,
            ctx: &mut EventCtx<'_>,
            event: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            if let (Some(pos), Some(id)) = (event.position(), ctx.recipient_id) {
                let back = ctx.to_window(pos);
                self.log.borrow_mut().push((id, pos, back));
            }
            EventResult::Ignored
        }
    }

    struct CursorHoldRequester {
        child: Option<WidgetId>,
        icon: openapp_geo::CursorIcon,
        accepts: bool,
    }

    impl crate::Renderable for CursorHoldRequester {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for CursorHoldRequester {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.child);
        }
        fn handle(
            &self,
            ctx: &mut EventCtx<'_>,
            _: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            ctx.hold_cursor_until_release(self.icon);
            if self.accepts {
                EventResult::Handled
            } else {
                EventResult::Ignored
            }
        }
    }

    #[test]
    fn cursor_hold_belongs_to_accepting_recipient_and_initiating_button() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_geo::CursorIcon;
            use openapp_platform::{Modifiers, MouseButton};
            // An accepting ancestor owns the request even though the target
            // path ends at its child. An ignored ancestor cannot steal a leaf's
            // hold. Entirely ignored paths publish no hold.
            for (parent_accepts, child_accepts) in [(true, false), (false, true), (false, false)] {
                let mut arena = WidgetArena::new();
                let (child, _) = arena.insert(Box::new(CursorHoldRequester {
                    child: None,
                    icon: CursorIcon::NsResize,
                    accepts: child_accepts,
                }));
                let (parent, _) = arena.insert(Box::new(CursorHoldRequester {
                    child: Some(child),
                    icon: CursorIcon::EwResize,
                    accepts: parent_accepts,
                }));
                let scope = SignalScope::new();
                let mut interception = crate::InterceptionStack::new();
                let mut focus = crate::DispatchEffects::default();
                let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus);
                let bounds = WidgetBounds::new(); // synthetic dispatch remains supported
                let event = openapp_platform::input_recipe::MouseDown {
                    pos: Point::default(),
                    button: MouseButton::Right,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build();
                dispatch(&arena, &bounds, &[parent, child], &event, &mut ctx);
                let expected = if parent_accepts {
                    Some(crate::event::GestureHold {
                        owner: parent,
                        button: MouseButton::Right,
                        icon: Some(CursorIcon::EwResize),
                    })
                } else if child_accepts {
                    Some(crate::event::GestureHold {
                        owner: child,
                        button: MouseButton::Right,
                        icon: Some(CursorIcon::NsResize),
                    })
                } else {
                    None
                };
                assert_eq!(ctx.take_hold_request(), expected);
                assert_eq!(ctx.take_hold_request(), None);
                dispatch(
                    &arena,
                    &bounds,
                    &[parent, child],
                    &UiEvent::MouseLeave,
                    &mut ctx,
                );
                assert_eq!(
                    ctx.take_hold_request(),
                    None,
                    "non-start events cannot renew a hold"
                );
            }
        });
    }

    struct MappingMutator {
        child: WidgetId,
        transform: Rc<std::cell::Cell<Affine>>,
    }

    impl crate::Renderable for MappingMutator {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for MappingMutator {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.push(self.child);
        }
        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new().transform({
                let input_transform = self.transform.clone();
                crate::MappingValue::computed(move |_bounds| input_transform.get())
            })
        }
        fn handle(
            &self,
            _ctx: &mut EventCtx<'_>,
            _event: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            self.transform.set(Affine::scale(4.0, 4.0));
            EventResult::Ignored
        }
    }

    #[test]
    fn transform_changes_in_capture_or_interceptor_apply_to_next_event_only() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let log: DeliveryLog = Rc::new(RefCell::new(Vec::new()));
            let (child, _) = arena.insert(Box::new(XfRecorder {
                children: vec![],
                transform: Affine::IDENTITY,
                scroll: None,
                log: log.clone(),
            }));
            let transform = Rc::new(std::cell::Cell::new(Affine::scale(2.0, 2.0)));
            let (root, _) = arena.insert(Box::new(MappingMutator {
                child,
                transform: transform.clone(),
            }));
            bounds.insert(root, Rect::new(0.0, 0.0, 400.0, 400.0));
            bounds.insert(child, Rect::new(0.0, 0.0, 100.0, 100.0));
            for intercept in [false, true] {
                transform.set(Affine::scale(2.0, 2.0));
                log.borrow_mut().clear();
                let scope = SignalScope::new();
                let mut interception = crate::InterceptionStack::new();
                if intercept {
                    interception.push(root, EventFilter::All);
                }
                let mut focus = crate::DispatchEffects::default();
                let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus);
                let event = mouse_down(Point::new(80.0, 80.0));
                dispatch(&arena, &bounds, &[root, child], &event, &mut ctx);
                let (delivered, round_trip) = recorded_for(&log.borrow(), child);
                assert_eq!(
                    delivered,
                    openapp_geo::space::Point::<openapp_geo::space::Committed>::new(40.0, 40.0),
                    "intercept={intercept}"
                );
                assert_eq!(round_trip, Point::new(80.0, 80.0));
                log.borrow_mut().clear();
                dispatch(&arena, &bounds, &[root, child], &event, &mut ctx);
                assert_eq!(
                    recorded_for(&log.borrow(), child).0,
                    openapp_geo::space::Point::<openapp_geo::space::Committed>::new(20.0, 20.0)
                );
            }
        });
    }

    /// `E = Tr(o)·T·Tr(−o)` — the effective child transform anchored at the
    /// widget's committed origin (the transform-tree contract).
    fn effective(origin: Point<Committed>, t: Affine) -> Affine {
        Affine::translate(origin.x, origin.y)
            .compose(t)
            .compose(Affine::translate(-origin.x, -origin.y))
    }

    /// Apply the fixture's independently composed recipient→window matrix.
    /// Input is the stored recipient frame; output is native event ingress.
    fn forward_to_window(matrix: Affine, point: Point<Committed>) -> Point<Window> {
        let [a, b, c, d, e, f] = matrix.as_array();
        Point::new(a * point.x + c * point.y + e, b * point.x + d * point.y + f)
    }

    fn mouse_down(pos: Point) -> UiEvent {
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: openapp_platform::MouseButton::Left,
            modifiers: openapp_platform::Modifiers::NONE,
            click_count: 1,
        }
        .build()
    }

    /// Resolve the hit path with the REAL hit-test and dispatch the event;
    /// returns the recorded (id, delivered, to_window) triples.
    fn hit_and_dispatch(
        arena: &WidgetArena,
        bounds: &WidgetBounds,
        root: WidgetId,
        pos: Point,
        log: &DeliveryLog,
    ) -> Vec<(
        WidgetId,
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        Point,
    )> {
        let path = crate::hit_test::hit_test(arena, bounds, root, pos);
        assert!(
            !path.is_empty(),
            "fixture: the probe point {pos:?} must hit the tree (path empty)",
        );
        let scope = SignalScope::new();
        let mut interception = crate::interception::InterceptionStack::new();
        let mut focus_request = crate::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        dispatch(arena, bounds, &path, &mouse_down(pos), &mut ctx);
        log.borrow().clone()
    }

    fn recorded_for(
        log: &[(
            WidgetId,
            openapp_geo::space::Point<openapp_geo::space::Committed>,
            Point,
        )],
        id: WidgetId,
    ) -> (
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        Point,
    ) {
        log.iter()
            .find(|(rid, _, _)| *rid == id)
            .map(|(_, p, b)| (*p, *b))
            .unwrap_or_else(|| panic!("fixture: no delivery recorded for {id:?} in {log:?}"))
    }

    fn approx<S, T>(a: openapp_geo::space::Point<S>, b: openapp_geo::space::Point<T>, what: &str) {
        assert!(
            (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
            "{what}: expected {b:?}, got {a:?}",
        );
    }

    /// A recipient under a SCALED ancestor receives `handle` pos in its own
    /// committed-bounds space (`E⁻¹·p_window`), while the transformed
    /// ancestor ITSELF (transform applies to children only, and it has no
    /// transformed ancestor of its own) still receives the raw window pos.
    #[test]
    fn transform_scaled_ancestor_delivers_committed_space_pos() {
        crate::runtime::tests_support::on_main(|| {
            let log: DeliveryLog = Rc::new(RefCell::new(Vec::new()));
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();

            let (child, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(child, Rect::new(30.0, 30.0, 20.0, 20.0));
            let parent_origin = Point::new(20.0, 20.0);
            let (parent, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![child],
                transform: Affine::scale(2.0, 2.0),
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(parent, Rect::new(20.0, 20.0, 100.0, 100.0));
            let (root, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![parent],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(root, Rect::new(0.0, 0.0, 200.0, 200.0));

            // Local target inside the child's stored rect; probe at its
            // on-screen (transformed-ink) position.
            let local = Point::<Committed>::new(35.0, 40.0);
            let e = effective(parent_origin, Affine::scale(2.0, 2.0));
            let screen = forward_to_window(e, local);

            let recs = hit_and_dispatch(&arena, &bounds, root, screen, &log);
            let (delivered, back) = recorded_for(&recs, child);
            approx(
                delivered,
                local,
                "delivered pos must be in the child's committed space (E⁻¹·p)",
            );
            approx(back, screen, "to_window must invert the full delivery map");
            // The transformed ancestor itself is NOT under a transform: raw
            // window delivery (and identity round-trip).
            let (p_parent, b_parent) = recorded_for(&recs, parent);
            approx(
                p_parent,
                screen,
                "the transforming ancestor gets window pos",
            );
            approx(b_parent, screen, "ancestor to_window is the identity here");
        });
    }

    /// A ROTATED ancestor (axes mix) — the delivered pos is the exact
    /// `E⁻¹·p_window`, not any additive shift.
    #[test]
    fn transform_rotated_ancestor_delivers_inverse_mapped_pos() {
        crate::runtime::tests_support::on_main(|| {
            let log: DeliveryLog = Rc::new(RefCell::new(Vec::new()));
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();

            let (child, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(child, Rect::new(100.0, 100.0, 40.0, 10.0));
            let origin = Point::new(100.0, 100.0);
            let rot = Affine::rotate(std::f32::consts::FRAC_PI_4);
            let (parent, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![child],
                transform: rot,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(parent, Rect::new(100.0, 100.0, 100.0, 100.0));
            let (root, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![parent],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(root, Rect::new(0.0, 0.0, 300.0, 300.0));

            let local = Point::<Committed>::new(120.0, 105.0);
            let screen = forward_to_window(effective(origin, rot), local);

            let recs = hit_and_dispatch(&arena, &bounds, root, screen, &log);
            let (delivered, back) = recorded_for(&recs, child);
            approx(delivered, local, "rotated delivery must be E⁻¹·p");
            approx(back, screen, "rotated to_window must round-trip");
        });
    }

    /// Transform OUTER + scroll INNER compose in the delivery exactly as in
    /// the hit descent: `delivered = (E⁻¹·p) + off`, NOT `E⁻¹·(p + off)`.
    /// The geometry makes the two orders differ by `off/2`, so a wrong-order
    /// implementation fails loudly.
    #[test]
    fn transform_and_scroll_compose_in_delivery_order() {
        crate::runtime::tests_support::on_main(|| {
            let log: DeliveryLog = Rc::new(RefCell::new(Vec::new()));
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();

            let (leaf, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(leaf, Rect::new(15.0, 50.0, 20.0, 20.0));
            let off = openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 30.0);
            let (viewport, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![leaf],
                transform: Affine::IDENTITY,
                scroll: Some(off),
                log: Rc::clone(&log),
            }));
            bounds.insert(viewport, Rect::new(10.0, 10.0, 80.0, 80.0));
            let origin = Point::new(10.0, 10.0);
            let scale = Affine::scale(2.0, 2.0);
            let (xf, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![viewport],
                transform: scale,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(xf, Rect::new(10.0, 10.0, 160.0, 160.0));
            let (root, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![xf],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(root, Rect::new(0.0, 0.0, 400.0, 400.0));

            // Choose the leaf-space target, walk it BACK up the descent:
            // content target L ⇒ pre-offset point p1 = L − off ⇒ window
            // probe p = E·p1.
            let local = Point::<Committed>::new(20.0, 55.0);
            let p1 = Point::new(local.x - off.x, local.y - off.y);
            let e = effective(origin, scale);
            let screen = forward_to_window(e, p1);
            // Sanity: the two candidate orders genuinely differ here.
            let wrong = e
                .invert()
                .unwrap()
                .transform_point(Point::<Window>::new(screen.x + off.x, screen.y + off.y));
            assert!(
                (wrong.y - local.y).abs() > 1.0,
                "fixture: E⁻¹·(p+off) must differ from (E⁻¹·p)+off",
            );

            let recs = hit_and_dispatch(&arena, &bounds, root, screen, &log);
            let (delivered, back) = recorded_for(&recs, leaf);
            approx(delivered, local, "delivery order must be (E⁻¹·p)+off");
            approx(back, screen, "transform+scroll to_window must round-trip");
        });
    }

    /// No-regression pin (GREEN pre-fix): a scroll-only chain (no transformed
    /// ancestor) keeps the byte-identical additive delivery `pos + off` and
    /// the additive `to_window` inverse.
    #[test]
    fn scroll_only_chain_keeps_additive_delivery() {
        crate::runtime::tests_support::on_main(|| {
            let log: DeliveryLog = Rc::new(RefCell::new(Vec::new()));
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();

            let (leaf, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(leaf, Rect::new(15.0, 50.0, 20.0, 20.0));
            let off = openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 30.0);
            let (viewport, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![leaf],
                transform: Affine::IDENTITY,
                scroll: Some(off),
                log: Rc::clone(&log),
            }));
            bounds.insert(viewport, Rect::new(10.0, 10.0, 80.0, 80.0));
            let (root, _h) = arena.insert(Box::new(XfRecorder {
                children: vec![viewport],
                transform: Affine::IDENTITY,
                scroll: None,
                log: Rc::clone(&log),
            }));
            bounds.insert(root, Rect::new(0.0, 0.0, 400.0, 400.0));

            let screen = Point::new(20.0, 25.0);
            let expected = Point::<Committed>::new(screen.x + off.x, screen.y + off.y);
            let recs = hit_and_dispatch(&arena, &bounds, root, screen, &log);
            let (delivered, back) = recorded_for(&recs, leaf);
            approx(delivered, expected, "additive path must stay pos + off");
            approx(back, screen, "additive to_window must stay pos − delta");
        });
    }
    // w4-07: interception must precede the actual keyboard PRESSED write,
    // while normal handlers still see the original T5 decision already applied.
    type ActivationAction = dyn Fn(&UiEvent<openapp_geo::space::Committed>) -> EventResult;
    struct ActivationProbe {
        activatable: std::rc::Rc<std::cell::Cell<bool>>,
        action: Box<ActivationAction>,
    }
    impl crate::Renderable for ActivationProbe {
        fn paint(
            &self,
            _: &mut crate::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for ActivationProbe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(openapp_geo::Size {
                width: 80.0,
                height: 30.0,
            }))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn is_focusable(&self) -> bool {
            true
        }
        fn activates_on_space_enter(&self) -> bool {
            self.activatable.get()
        }
        fn handle(
            &self,
            _: &mut EventCtx<'_>,
            event: &UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            (self.action)(event)
        }
    }
    fn activation_probe(
        action: impl Fn(&UiEvent<openapp_geo::space::Committed>) -> EventResult + 'static,
    ) -> ActivationProbe {
        ActivationProbe {
            activatable: std::rc::Rc::new(std::cell::Cell::new(true)),
            action: Box::new(action),
        }
    }
    fn activation_key(key: openapp_platform::Key, repeat: bool) -> UiEvent {
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: openapp_platform::Modifiers::NONE,
            repeat,
        }
        .build()
    }

    #[test]
    fn consuming_interceptor_never_observes_or_leaves_underlay_keyboard_pressed() {
        crate::runtime::tests_support::on_main(|| {
            for key in [openapp_platform::Key::Space, openapp_platform::Key::Enter] {
                let mut runtime = crate::Runtime::new(openapp_platform::WindowId::MAIN);
                let calls = std::rc::Rc::new(std::cell::Cell::new(0));
                let target_calls = calls.clone();
                let (target, _) =
                    runtime.insert_dyn_scoped(Box::new(activation_probe(move |event| {
                        if matches!(event, UiEvent::KeyDown { .. }) {
                            target_calls.set(target_calls.get() + 1);
                        }
                        EventResult::Handled
                    })));
                runtime.set_root(target);
                runtime.set_focus(Some(target));
                let bits = runtime.arena().pseudo_state_source(target).unwrap();
                let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let output = observed.clone();
                let (interceptor, handle) =
                    runtime.insert_dyn_scoped(Box::new(activation_probe(move |event| {
                        if matches!(event, UiEvent::KeyDown { .. }) {
                            output
                                .borrow_mut()
                                .push(bits.peek() & crate::pseudo::PRESSED);
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    })));
                let _ = interceptor;
                runtime.register_interceptor(handle, EventFilter::KeyboardOnly);
                assert_eq!(
                    runtime.dispatch_event(&activation_key(key.clone(), false)),
                    EventResult::Handled
                );
                assert_eq!(
                    *observed.borrow(),
                    [0],
                    "rollback after interception would still expose the forbidden pulse"
                );
                assert_eq!(
                    runtime.arena().pseudo_state_bits(target) & crate::pseudo::PRESSED,
                    0
                );
                assert_eq!(calls.get(), 0);
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: openapp_platform::Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(
                    runtime.arena().pseudo_state_bits(target) & crate::pseudo::PRESSED,
                    0
                );
            }
        });
    }

    #[test]
    fn ignored_interceptor_cannot_retarget_the_captured_activation_decision() {
        crate::runtime::tests_support::on_main(|| {
            for key in [openapp_platform::Key::Space, openapp_platform::Key::Enter] {
                let mut runtime = crate::Runtime::new(openapp_platform::WindowId::MAIN);
                let state = std::rc::Rc::new(std::cell::RefCell::new(
                    None::<openapp_signals::ReadSignal<crate::PseudoBits>>,
                ));
                let target_state = state.clone();
                let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let target_observed = observed.clone();
                let probe = activation_probe(move |event| {
                    if matches!(event, UiEvent::KeyDown { .. }) {
                        target_observed.borrow_mut().push(
                            target_state.borrow().as_ref().unwrap().peek() & crate::pseudo::PRESSED,
                        );
                        EventResult::Handled
                    } else {
                        EventResult::Ignored
                    }
                });
                let original_activatable = probe.activatable.clone();
                let (original, _) = runtime.insert_dyn_scoped(Box::new(probe));
                let (replacement, _) =
                    runtime.insert_dyn_scoped(Box::new(activation_probe(|_| EventResult::Ignored)));
                runtime.set_root(original);
                runtime.set_focus(Some(original));
                let original_bits = runtime.arena().pseudo_state_source(original).unwrap();
                *state.borrow_mut() = Some(original_bits.clone());
                // The focus cell (read-only outside the crate since w7-18a)
                // permits a real immediate focus change from inside this
                // otherwise-Ignored interceptor.
                let focus = runtime.focus().focused_cell_for_test();
                let (_, handle) =
                    runtime.insert_dyn_scoped(Box::new(activation_probe(move |event| {
                        if matches!(event, UiEvent::KeyDown { .. }) {
                            assert_eq!(original_bits.peek() & crate::pseudo::PRESSED, 0);
                            focus.set(Some(replacement));
                            original_activatable.set(false);
                        }
                        EventResult::Ignored
                    })));
                runtime.register_interceptor(handle, EventFilter::KeyboardOnly);
                runtime.dispatch_event(&activation_key(key.clone(), false));
                assert_eq!(
                    *observed.borrow(),
                    [crate::pseudo::PRESSED],
                    "normal handler must see the pre-interception decision applied"
                );
                assert_eq!(runtime.focus().focused().unwrap().id(), replacement);
                assert_eq!(
                    runtime.arena().pseudo_state_bits(replacement) & crate::pseudo::PRESSED,
                    0
                );
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key,
                        modifiers: openapp_platform::Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(
                    runtime.arena().pseudo_state_bits(original) & crate::pseudo::PRESSED,
                    0,
                    "KeyUp must release the original applied target despite the focus move"
                );
            }
        });
    }

    #[test]
    fn consumed_repeat_does_not_erase_the_prior_keyboard_release_target() {
        crate::runtime::tests_support::on_main(|| {
            let mut runtime = crate::Runtime::new(openapp_platform::WindowId::MAIN);
            let (target, _) =
                runtime.insert_dyn_scoped(Box::new(activation_probe(|_| EventResult::Ignored)));
            runtime.set_root(target);
            runtime.set_focus(Some(target));
            let (_, handle) = runtime.insert_dyn_scoped(Box::new(activation_probe(|event| {
                if matches!(event, UiEvent::KeyDown { repeat: true, .. }) {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            })));
            runtime.register_interceptor(handle, EventFilter::KeyboardOnly);
            runtime.dispatch_event(&activation_key(openapp_platform::Key::Space, false));
            assert_ne!(
                runtime.arena().pseudo_state_bits(target) & crate::pseudo::PRESSED,
                0
            );
            runtime.dispatch_event(&activation_key(openapp_platform::Key::Space, true));
            assert_ne!(
                runtime.arena().pseudo_state_bits(target) & crate::pseudo::PRESSED,
                0
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key: openapp_platform::Key::Space,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(target) & crate::pseudo::PRESSED,
                0
            );
        });
    }
}

#[cfg(test)]
mod lower_e_event_projections {
    use super::*;
    #[test]
    fn canonical_names_cover_lifecycle_and_file_drop_positions() {
        let point = openapp_geo::Point::new(7.0, 9.0);
        let drop = UiEvent::FileDrop {
            paths: Vec::new(),
            pos: point,
        };
        assert_eq!(drop.kind(), "file_drop");
        assert_eq!(drop.position(), Some(point));
        let events: [UiEvent; 5] = [
            UiEvent::ModifiersChanged {
                modifiers: openapp_platform::Modifiers::NONE,
            },
            UiEvent::PointerCancelled,
            UiEvent::ImeModelCommitted,
            UiEvent::ImeModelPreeditChanged,
            UiEvent::ImeDisabled,
        ];
        let names = [
            "modifiers_changed",
            "pointer_cancelled",
            "ime_model_committed",
            "ime_model_preedit_changed",
            "ime_disabled",
        ];
        for (event, name) in events.iter().zip(names) {
            assert_eq!(event.kind(), name);
            assert_eq!(event.position(), None);
        }
    }
}
