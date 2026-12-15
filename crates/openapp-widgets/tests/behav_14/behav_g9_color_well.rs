//! **G9/G6 (UI-parity) — `ColorWell`: a compact color swatch that opens the
//! full `ColorPicker` HSV panel in a live popup.**
//!
//! Before this, `ColorPicker` shipped ONLY the ~160×184 inline HSV panel, so a
//! text-color / highlight control in a ~28px formatting toolbar had to clip the
//! whole panel inside a sized `scroll_area(..)`. `ColorWell` is the macOS
//! `NSColorWell` idiom — a small swatch painted with the current color that
//! opens a composite panel (preset strip + "No color" row + `ColorPicker`) on
//! click. G114: the binding is a caller-owned `Signal<Option<Color>>` (`None`
//! is "no colour"), threaded to the hosted HSV panel through the well's bridge.
//!
//! # Band-aid immunity
//!
//! Every observable is REAL runtime / signal / paint state:
//! - the swatch fill is the recorded `MockPainter` `FillRrect { Solid }` color
//!   from a genuine `Runtime::paint` pass;
//! - the popup is the LIVE `Runtime::popup_stack` (`popup_stack_depth` +
//!   a `downcast_ref::<Popup<ColorPicker>>`), driven through the production
//!   `ctx.mount_popup` path (the DatePicker precedent);
//! - the write-back is the caller-owned `Signal<Color>` moving under a drag on
//!   the hosted picker (`color.peek()`), NOT a return value / trace proxy.
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting `ColorWell::paint`'s `fill_rrect(.., Solid(cur))` → the swatch
//!   never paints the bound color → `swatch_paints_bound_color` re-REDs.
//! - Reverting `ctx.mount_popup(self.build_picker_popup())` in `handle` → the
//!   click mounts nothing → `click_opens_color_picker_popup` re-REDs.
//! - The hosted picker's own `self.color.set(..)` writing the SHARED signal is
//!   what greens `popup_drag_writes_shared_signal`.

#![forbid(unsafe_code)]

use std::any::Any;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{color_well, ColorPicker, ColorWell};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A window comfortably hosting the compact swatch AND the ~160×184 popup panel.
const SURFACE: Size = Size {
    width: 220.0,
    height: 260.0,
};

/// Mount a single `ColorWell` as the runtime root, laid out + painted so its
/// `trigger_bounds` cache (the swatch hit rect) is populated before any event is
/// dispatched. The self-managing prod-mount path (`insert_dyn` / `set_root` /
/// `layout` / `paint`) — NO `finalize()`, NO reactive node — mirroring
/// `color_picker_drag_behavior.rs`. Returns the runtime, the root id, and the
/// swatch fill captured from THIS (first) paint. `Runtime::paint` is
/// damage-gated — a subsequent CLEAN paint (nothing dirty) emits nothing — so
/// callers that need a fresh fill must first DIRTY the widget (e.g. via a bound
/// `Signal::set`) before repainting.
fn mount_painted_well(rt_seed: u64, well: ColorWell) -> (Runtime, WidgetId, Color) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(well));
    runtime.set_root(id);
    runtime.layout(SURFACE);
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock as &mut dyn Painter);
    let fill = first_solid_rrect_fill(&mock);
    (runtime, id, fill)
}

/// First `FillRrect` carrying a `Paint::Solid` color from a fresh paint pass —
/// the swatch's own background. Panics loudly if the well never painted a solid
/// rounded-rect (so a paint regression is a hard failure, never a vacuous pass).
fn first_solid_rrect_fill(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect{{ paint: Paint::Solid(..) }} from the \
         ColorWell's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
}

/// Borrow the topmost mounted popup as a `Popup<ColorPicker>`, or `None` (a
/// band-aid-immune downcast that catches a "mount an empty / other popup").
fn with_color_popup<R>(runtime: &Runtime, f: impl FnOnce(&ColorPicker) -> R) -> Option<R> {
    let popup_id = runtime.popup_stack_topmost_id()?.widget_id();
    // G114 — the popup content is now a composite column (an optional preset
    // strip + the "No color" row + the HSV panel), so the hosted `ColorPicker`
    // is a DESCENDANT of the mounted popup, not its first child. Find it in the
    // popup subtree (still band-aid-immune: no popup / a non-picker popup ⇒
    // `None`).
    let picker_id = runtime.descendants(popup_id).into_iter().find(|id| {
        runtime
            .arena()
            .get(*id)
            .map(|w| (w as &dyn Any).is::<ColorPicker>())
            .unwrap_or(false)
    })?;
    let arena_ref = runtime.arena();
    let body = (arena_ref.get(picker_id)? as &dyn Any).downcast_ref::<ColorPicker>()?;
    Some(f(body))
}

/// The center of the swatch hit rect (read from the well's cached
/// `trigger_bounds`), where a `MouseDown` opens the panel.
fn swatch_center(runtime: &Runtime, root: WidgetId) -> Point {
    let arena_ref = runtime.arena();
    let well = (arena_ref.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<ColorWell>()
        .expect("root is a ColorWell");
    let r = well
        .trigger_bounds_for_test()
        .expect("swatch trigger_bounds populated after paint");
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

// ─────────────────────────────────────────────────────────────────────────
// (1) The swatch paints the BOUND color, and the well tracks the bound signal.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn swatch_paints_and_tracks_bound_color() {
    on_main(|| {
        // (a) The swatch fill IS the bound color — proven at TWO distinct seeds
        // so a matching fill cannot be a coincidental constant (paint reads
        // `color.get()`, not a hardcoded color).
        let seed_a = Color::rgb(0x20, 0x80, 0xC0);
        let fill_a = mount_painted_well(0xC9_00_01, color_well(Signal::new(Some(seed_a)))).2;
        assert_eq!(
            fill_a, seed_a,
            "G9 (1a): the ColorWell swatch must paint the bound color {seed_a:?}. \
             Got {fill_a:?}. AP#18: reverting `fill_rrect(.., Solid(cur))` re-REDs."
        );
        let seed_b = Color::rgb(0xE0, 0x10, 0x30);
        let fill_b = mount_painted_well(0xC9_00_11, color_well(Signal::new(Some(seed_b)))).2;
        assert_eq!(
            fill_b, seed_b,
            "G9 (1a): a well bound to {seed_b:?} paints THAT color (the swatch \
             reads the signal, not a constant). Got {fill_b:?}."
        );

        // (b) The well TRACKS the bound signal — an external `color.set` moves
        // the swatch's live color, observable through its a11y value (the same
        // #RRGGBB read-out `ColorPicker` publishes; the coverage idiom for
        // signal-tracking without a re-paint). Also pins the net-new
        // `AxRole::ColorWell` publish.
        let color = Signal::new(Some(seed_a));
        let well = color_well(color.clone());
        let n0 = <ColorWell as Widget>::accessibility(&well).expect("a11y node");
        assert_eq!(n0.role, openapp_a11y::AxRole::ColorWell, "G9 (1b): role");
        assert_eq!(
            n0.value.as_deref(),
            Some("#2080C0"),
            "G9 (1b): the a11y value is the current color's hex. Got {:?}.",
            n0.value
        );
        color.set(Some(seed_b));
        let n1 = <ColorWell as Widget>::accessibility(&well).expect("a11y node after set");
        assert_eq!(
            n1.value.as_deref(),
            Some("#E01030"),
            "G9 (1b): after `color.set` the well tracks the bound signal (a11y \
             value reflects the new color). Got {:?}.",
            n1.value
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) A click on the swatch mounts exactly one REAL `Popup<ColorPicker>`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn click_opens_color_picker_popup() {
    on_main(|| {
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        let (mut runtime, root, _fill) = mount_painted_well(0xC9_00_02, color_well(color));

        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "G9 (2): no popup before the swatch click"
        );

        let pos = swatch_center(&runtime, root);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        runtime.tick(&[], SURFACE, &mut MockPainter::new());

        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "G9 (2): a swatch click MUST mount exactly one popup (depth 0 -> 1). \
             If 0, the handler mounts nothing (a neutralized PopupWhen host, AP#18)."
        );
        let is_picker = with_color_popup(&runtime, |_p| true).unwrap_or(false);
        assert!(
            is_picker,
            "G9 (2): the mounted popup MUST downcast to `Popup<ColorPicker>` (a \
             real HSV panel, not an empty/other popup band-aid)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) A disabled ColorWell never opens.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn disabled_well_never_opens() {
    on_main(|| {
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        let (mut runtime, root, _fill) =
            mount_painted_well(0xC9_00_03, color_well(color).disabled(true));

        let pos = swatch_center(&runtime, root);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "G9 (3): a `.disabled(true)` ColorWell must NOT open its panel on \
             click (popup_stack_depth stays 0)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (4) A drag on the hosted picker writes back through the well's SHARED signal
//     + fires on_change, and the popup stays open (color-popover semantics).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn popup_drag_writes_shared_signal() {
    on_main(|| {
        // Seed a saturated CYAN (hue 180°) so a hue drag to the far right end of
        // the strip visibly moves the color (a low-saturation seed would barely
        // change under a hue drag).
        let seed = Color::from_hsv(180.0, 1.0, 1.0, 1.0);
        let color = Signal::new(Some(seed));
        let (changes, _watch) = common::watch_changes(&color);
        let (mut runtime, root, _fill) = mount_painted_well(0xC9_00_04, color_well(color.clone()));

        // Open the panel.
        let pos = swatch_center(&runtime, root);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        runtime.tick(&[], SURFACE, &mut MockPainter::new());
        assert_eq!(runtime.popup_stack_depth(), 1, "G9 (4): panel opened");

        // Paint so the hosted ColorPicker lays out + populates its `hue_rect`
        // (the runtime's paint_popups pass paints the overlay).
        let mut mock = MockPainter::new();
        runtime.paint(&mut mock as &mut dyn Painter);

        // Read the hosted picker's hue strip rect + drive a drag to its far
        // right through the SAME production path the pointer arm uses.
        let hue_rect = with_color_popup(&runtime, |p| p.hue_rect_for_test())
            .expect("G9 (4): a Popup<ColorPicker> must be mounted");
        assert!(
            hue_rect.size.width > 1.0 && hue_rect.size.height > 1.0,
            "G9 (4): the hosted ColorPicker must have painted (non-degenerate \
             hue_rect); got {hue_rect:?}"
        );
        let drag_to = openapp_geo::space::Point::new(
            hue_rect.origin.x + hue_rect.size.width * 0.95,
            hue_rect.origin.y + hue_rect.size.height * 0.5,
        );
        with_color_popup(&runtime, |p| p.drag_hue_to_for_test(drag_to))
            .expect("G9 (4): drive the hue drag on the hosted picker");
        // G114 — the hosted picker writes the well's `bridge`; the well's
        // `bridge_effect` mirrors it into the model as `Some(_)` at the flush.
        openapp_signals::SignalRuntime::flush();

        // (c.1) The bound signal moved off the seed (SIGNAL WRITE through the
        // SHARED handle — the popup binds the well's own model via the bridge).
        let now = color.peek();
        assert_ne!(
            now,
            Some(seed),
            "G9 (4): a hue drag in the hosted panel must settle the well's SHARED \
             `Signal<Option<Color>>` at `Some(new)` (color.peek() moved off the \
             cyan seed). If unchanged, the popup is not bound to the well's model."
        );

        // (c.2) on_change fired (shared into the hosted picker's on_change).
        openapp_signals::SignalRuntime::flush();
        assert!(
            !changes.borrow().is_empty(),
            "G9 (4): the well's on_change must fire on the hosted panel drag."
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *changes.borrow().last().unwrap(),
            now,
            "G9 (4): the last on_change color must equal the signal's new value."
        );

        // (c.3) The popup STAYS open — a color drag is continuous (unlike a
        // DatePicker day-click which commits-and-dismisses).
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "G9 (4): a drag must NOT dismiss the color popover (it stays open \
             until an outside-click / Escape)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (5) Escape dismisses the open color popover.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn escape_dismisses_popover() {
    on_main(|| {
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        let (mut runtime, root, _fill) = mount_painted_well(0xC9_00_05, color_well(color));

        let pos = swatch_center(&runtime, root);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        runtime.tick(&[], SURFACE, &mut MockPainter::new());
        assert_eq!(runtime.popup_stack_depth(), 1, "G9 (5): panel opened");

        // Escape → the popup's dismiss-on-escape arm tears it down.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "G9 (5): Escape must dismiss the open color popover (depth 1 -> 0)."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// G114 — the well binds `Signal<Option<Color>>`: `None` is "no colour".
//
// These witnesses pin the four G114 invariants through the PUBLIC API + the
// painter record / HeadlessHarness, never a literal RGB or derived geometry:
//   (G114-1) a `None` well renders the "none" glyph (a `stroke_path` slash),
//            a `Some` well renders a colour fill and NO slash;
//   (G114-2) picking a preset writes `Some(that colour)` exactly once;
//   (G114-3) the "No colour" row writes `None` exactly once;
//   (G114-4) the keyboard reaches the "No colour" row (focus + Enter), and AT
//            names it (`AxRole::Button` / "No color").
// AP#18: reverting `paint_none_slash` re-REDs (G114-1); reverting the panel's
// `PresetSwatch`/`NoneRow` children re-REDs (G114-2/3/4).
// ═════════════════════════════════════════════════════════════════════════

/// Mount a single well as the root, laid out + painted, returning the runtime,
/// root id, and the captured `MockPainter` (so a witness can inspect the whole
/// recorded call stream — the `None`-glyph slash discriminator).
fn mount_and_capture(rt_seed: u64, well: ColorWell) -> (Runtime, WidgetId, MockPainter) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(well));
    runtime.set_root(id);
    runtime.layout(SURFACE);
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock as &mut dyn Painter);
    (runtime, id, mock)
}

/// Whether the painter recorded at least one `stroke_path` — the "none" glyph
/// slash. (Under the no-skia test build the `Path` geometry is empty, but the
/// CALL is recorded regardless, so its PRESENCE is the band-aid-immune signal.)
fn has_stroke_path(painter: &MockPainter) -> bool {
    painter
        .calls
        .iter()
        .any(|c| matches!(c, PaintCall::StrokePath { .. }))
}

/// Whether the painter recorded a solid rrect fill equal to `c` — the swatch's
/// colour fill.
fn has_solid_rrect_fill(painter: &MockPainter, c: Color) -> bool {
    painter.calls.iter().any(|call| {
        matches!(
            call,
            PaintCall::FillRrect { paint: Paint::Solid(f), .. } if *f == c
        )
    })
}

/// Find the first descendant of `popup_id` whose published a11y NAME equals
/// `name` (the panel's "No color" row / a preset swatch named by its hex).
fn find_by_ax_name(runtime: &Runtime, popup_id: WidgetId, name: &str) -> Option<WidgetId> {
    runtime.descendants(popup_id).into_iter().find(|id| {
        runtime
            .arena()
            .get(*id)
            .and_then(|w| w.accessibility())
            .and_then(|n| n.name)
            .as_deref()
            == Some(name)
    })
}

/// Open the well's panel via a swatch click + paint it, returning the mounted
/// popup id (the panel subtree root).
fn open_panel(runtime: &mut Runtime, root: WidgetId) -> WidgetId {
    let pos = swatch_center(runtime, root);
    let _ = runtime.dispatch_event(&{
        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    openapp_signals::SignalRuntime::flush();
    runtime.tick(&[], SURFACE, &mut MockPainter::new());
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock as &mut dyn Painter);
    runtime
        .popup_stack_topmost_id()
        .expect("G114: the panel opened")
        .widget_id()
}

// ─────────────────────────────────────────────────────────────────────────
// (G114-1) A `None` well renders the "none" glyph; a `Some` well does not.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn none_swatch_renders_none_glyph() {
    on_main(|| {
        // `None` → the empty-well slash is stroked, and there is NO colour fill.
        let (_rt_none, _id, mock_none) =
            mount_and_capture(0x0114_0001, color_well(Signal::new(None)));
        assert!(
            has_stroke_path(&mock_none),
            "G114-1: a `None` ColorWell must render the 'no colour' glyph (a \
             stroked diagonal slash). Recorded calls = {:?}. AP#18: reverting \
             `paint_none_slash` drops the StrokePath and re-REDs.",
            mock_none.calls
        );

        // `Some(colour)` → a colour fill is painted and NO slash appears (the
        // slash is exclusive to the absence).
        let seed = Color::rgb(0x20, 0x80, 0xC0);
        let (_rt_some, _id2, mock_some) =
            mount_and_capture(0x0114_0002, color_well(Signal::new(Some(seed))));
        assert!(
            has_solid_rrect_fill(&mock_some, seed),
            "G114-1: a `Some` ColorWell paints the bound colour fill. Recorded \
             calls = {:?}.",
            mock_some.calls
        );
        assert!(
            !has_stroke_path(&mock_some),
            "G114-1: a `Some` ColorWell must NOT render the 'none' slash (the \
             slash is exclusive to the `None` absence). Recorded calls = {:?}.",
            mock_some.calls
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (G114-4 name half + AX) The well's a11y VALUE announces the absence.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn none_well_a11y_value_names_the_absence() {
    on_main(|| {
        let color = Signal::new(None);
        let well = color_well(color.clone());
        let n = <ColorWell as Widget>::accessibility(&well).expect("a11y node");
        assert_eq!(
            n.role,
            openapp_a11y::AxRole::ColorWell,
            "G114: the role stays ColorWell for a `None` binding."
        );
        assert_eq!(
            n.value.as_deref(),
            Some("No color"),
            "G114: a `None` well announces the cleared attribute as its a11y \
             value. Got {:?}.",
            n.value
        );
        // Setting a colour flips the value to the live hex (tracks the signal).
        color.set(Some(Color::rgb(0xE0, 0x10, 0x30)));
        let n2 = <ColorWell as Widget>::accessibility(&well).expect("a11y node");
        assert_eq!(
            n2.value.as_deref(),
            Some("#E01030"),
            "G114: after `color.set(Some(..))` the well announces the hex. Got {:?}.",
            n2.value
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (G114-2) Picking a preset writes `Some(that colour)` exactly once.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn preset_pick_writes_some_once() {
    on_main(|| {
        let red = Color::rgb(0xFF, 0x00, 0x00);
        let green = Color::rgb(0x00, 0xC0, 0x40);
        // Seed a colour distinct from every preset so the pick is a real change.
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        let well = color_well(color.clone()).presets(vec![red, green]);
        let (mut runtime, root, _mock) = mount_and_capture(0x0114_0003, well);

        let popup_id = open_panel(&mut runtime, root);

        // The AX name of a preset swatch is its hex — find the RED one.
        let red_id = find_by_ax_name(&runtime, popup_id, "#FF0000").expect(
            "G114-2: the panel must host a preset swatch AX-named by its hex \
             (the preset strip). If absent, `.presets(..)` did not build the strip.",
        );

        // Count only the changes caused by the pick.
        let (changes, _watch) = common::watch_changes(&color);
        runtime.set_focus(Some(red_id));
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            color.peek(),
            Some(red),
            "G114-2: activating the RED preset must write `Some(RED)`. Got {:?}.",
            color.peek()
        );
        assert_eq!(
            changes.borrow().len(),
            1,
            "G114-2: the preset pick must write the model EXACTLY once (no bridge \
             double-fire). Recorded changes = {:?}.",
            changes.borrow()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (G114-3 + G114-4) The keyboard reaches the "No colour" row, which writes
// `None` exactly once; AT names it `AxRole::Button` / "No color".
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn none_row_writes_none_once_via_keyboard() {
    on_main(|| {
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        let well = color_well(color.clone());
        let (mut runtime, root, _mock) = mount_and_capture(0x0114_0004, well);

        let popup_id = open_panel(&mut runtime, root);

        // AX names it — the panel hosts a Button named "No color".
        let none_id = find_by_ax_name(&runtime, popup_id, "No color").expect(
            "G114-3/4: the panel must host a 'No color' row (AX-named). If absent, \
             the panel did not build the none row.",
        );
        {
            let arena = runtime.arena();
            let node = arena
                .get(none_id)
                .and_then(|w| w.accessibility())
                .expect("none row a11y node");
            assert_eq!(
                node.role,
                openapp_a11y::AxRole::Button,
                "G114-4: the 'No color' row is an actionable Button for AT."
            );
        }

        // The keyboard reaches it: focus + Enter clears the model to `None`.
        let (changes, _watch) = common::watch_changes(&color);
        runtime.set_focus(Some(none_id));
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            color.peek(),
            None,
            "G114-3: activating the 'No color' row via the KEYBOARD must write \
             `None` (take the colour off). Got {:?}.",
            color.peek()
        );
        assert_eq!(
            changes.borrow().len(),
            1,
            "G114-3: the none row must write the model EXACTLY once. Recorded \
             changes = {:?}.",
            changes.borrow()
        );
    });
}
