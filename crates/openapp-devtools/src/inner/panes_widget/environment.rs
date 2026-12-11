//! [`EnvironmentPane`], the Environment workspace's LEFT pane: live
//! framework-seam toggles (Graphite Rail + Inspector).
//!
//! # What it answers
//!
//! "What does my UI look like under a different environment?" — the question
//! the harness answers in tests via `HeadlessEnv` / `set_headless_system_theme`
//! / `set_headless_accessibility_prefs` / `set_headless_scale_factor`, surfaced
//! LIVE. Two [`pane_kit::section`] groups — APPEARANCE (System theme, Reduce
//! motion, Increase contrast) and WINDOW (Window focus, Occlusion, Power pause,
//! Device scale) — of real interactive controls, each bound to a pane-owned
//! [`Signal`]. A scope-local effect turns each Signal change into ONE
//! [`devtools_bridge`] request applied to the LIVE inspected window (the SAME
//! runtime seams `set_headless_*` drive), so flipping a toggle re-themes /
//! re-scales / freezes the real app.
//!
//! # Opening the tool changes nothing
//!
//! Every control starts UNSET — "no override" is a value of its own — and
//! sends nothing until the user touches it: constructing the pane queues no
//! request. The theme's unset state is its "System" segment; every other row
//! carries an "auto" chip, highlighted while the row is unset — and an unset
//! row SHOWS the effective value, read live (the system's accessibility
//! preferences, the inspected window's published environment). Pressing a
//! row's chip clears its override and gives back what it overrode: the theme
//! each window's recorded intent, the accessibility preferences the system's
//! own (an override LAYER, the backend is never replaced), the device scale
//! the window's own. Window focus, occlusion and power pause send nothing on
//! clearing — the next real platform event is the truth. Closing the tool
//! (dropping the pane) gives back every override it still holds.
//!
//! # No feedback loop
//!
//! The pane never subscribes to an inspected-window signal. It owns its own
//! control Signals; the effects READ them and PUSH bridge requests. The
//! inspected window observes the request on its next tick's top-of-frame drain.
//! Nothing flows back into the DevTools reactive graph.
//!
//! # Composition
//!
//! Unlike the custom-paint leaf panes ([`super::frame::FramePane`]), this pane
//! HOSTS real interactive children ([`switch`], [`segmented_control`]) so a
//! developer — and a `find_by_label`-driven witness — reaches
//! them through the genuine AX + pointer paths. It is a self-pinned
//! `StructuralContainer`: the children are solved for their intrinsic sizes,
//! then re-stamped at the right-aligned per-row rects [`Self::structural_placement`]
//! returns; the pane's own `paint` draws the pane surface, header, section
//! bands, row labels, and the per-row "synced" dots BEHIND them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::Paint;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{EffectHandle, Signal};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::Accessible as _;
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};
use openapp_widgets::{segmented_control, switch};

use crate::inner::devtools_palette as dp;
use crate::inner::pane_kit;

/// System-theme segment indices. `THEME_SYSTEM` is the unset state (no
/// override: each window keeps its own theme intent) and the default.
const THEME_SYSTEM: usize = 0;
const THEME_LIGHT: usize = 1;
const THEME_DARK: usize = 2;

/// Device-scale preset segment indices → scale factor.
const SCALE_PRESETS: [f32; 3] = [1.0, 2.0, 3.0];
// Auto is not a manual preset: every preset remains a real user choice.
const SCALE_AUTO: usize = 3;

/// Per-row pitch (matches [`pane_kit::TOGGLE_ROW_HEIGHT`]).
const ROW_H: f32 = pane_kit::TOGGLE_ROW_HEIGHT;
/// Section band pitch.
const SEC_H: f32 = pane_kit::SECTION_HEIGHT;
/// Header band pitch.
const HEADER_H: f32 = pane_kit::HEADER_HEIGHT;
/// Right inset the controls are aligned to.
const INSET: f32 = pane_kit::INSET;
/// The "synced" dot radius.
const DOT_R: f32 = 3.0;

/// Which control a `child_ids` slot holds (index == declaration order).
const N_CHILDREN: usize = 7;
const C_THEME: usize = 0;
const C_REDUCE_MOTION: usize = 1;
const C_CONTRAST: usize = 2;
const C_FOCUS: usize = 3;
const C_OCCLUSION: usize = 4;
const C_POWER: usize = 5;
const C_SCALE_SEG: usize = 6;

/// The y-offset (from the pane's top) of each control's ROW, in child-index
/// order.
fn row_top(child: usize) -> f32 {
    // header (HEADER_H) · section APPEARANCE (SEC_H) · 3 rows ·
    // section WINDOW (SEC_H) · 4 rows.
    let appearance = HEADER_H + SEC_H;
    let window = appearance + 3.0 * ROW_H + SEC_H;
    match child {
        C_THEME => appearance,
        C_REDUCE_MOTION => appearance + ROW_H,
        C_CONTRAST => appearance + 2.0 * ROW_H,
        C_FOCUS => window,
        C_OCCLUSION => window + ROW_H,
        C_POWER => window + 2.0 * ROW_H,
        C_SCALE_SEG => window + 3.0 * ROW_H,
        _ => 0.0,
    }
}

/// A control Signal whose effect answers the USER only: not the
/// construction value, and not a write the pane makes itself to show a
/// cleared row's unset state ([`Self::set_quietly`]).
#[derive(Clone)]
struct Quiet<T: Clone + PartialEq + Send + std::fmt::Debug + 'static> {
    signal: Signal<T>,
    /// The value of the pane's own last quiet write, until its effect run
    /// swallows it.
    echo: Rc<RefCell<Option<T>>>,
}

impl<T: Clone + PartialEq + Send + std::fmt::Debug + 'static> Quiet<T> {
    fn new(value: T) -> Self {
        Self {
            signal: Signal::new(value),
            echo: Rc::new(RefCell::new(None)),
        }
    }

    /// Show `value` without it counting as the user's choice.
    fn set_quietly(&self, value: T) {
        if self.signal.peek() != value {
            *self.echo.borrow_mut() = Some(value.clone());
            self.signal.set(value);
        }
    }

    /// An effect that calls `on_user` with every value the user writes.
    fn on_user(&self, on_user: impl Fn(T) + 'static) -> EffectHandle {
        let signal = self.signal.clone();
        let echo = Rc::clone(&self.echo);
        let construction = Cell::new(true);
        openapp_signals::guarded_root_effect(move || {
            let value = signal.get();
            if construction.replace(false) {
                return;
            }
            if echo.borrow().as_ref() == Some(&value) {
                *echo.borrow_mut() = None;
                return;
            }
            on_user(value);
        })
    }
}

/// Which overrides the pane holds. The theme's is its segment
/// (anything but [`THEME_SYSTEM`]).
#[derive(Default)]
struct Overrides {
    accessibility: Cell<bool>,
    /// The system's preferences when the accessibility override began — what
    /// a cleared row shows again.
    accessibility_base: Cell<AccessibilityPreferences>,
    focus: Cell<bool>,
    occlusion: Cell<bool>,
    power: Cell<bool>,
    scale: Cell<bool>,
}

/// DevTools Environment pane — live framework-seam toggles.
///
/// Every control Signal is held on the struct: a row's "auto" chip (a
/// custom-painted affordance in `handle`) clears the row and shows its unset
/// state again, and closing the pane gives back what it still overrides.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct EnvironmentPane {
    /// The inspected window the requests target.
    target: WindowId,
    /// The theme segment ([`THEME_SYSTEM`] = no override).
    theme: Quiet<usize>,
    #[cfg(any(test, feature = "__test-support"))]
    reduce_motion: Quiet<bool>,
    #[cfg(any(test, feature = "__test-support"))]
    contrast: Quiet<bool>,
    #[cfg(any(test, feature = "__test-support"))]
    window_focused: Quiet<bool>,
    #[cfg(any(test, feature = "__test-support"))]
    occluded: Quiet<bool>,
    #[cfg(any(test, feature = "__test-support"))]
    power_paused: Quiet<bool>,
    /// The manual scale choice (`0`/`1`/`2`), or auto (`3`); the displayed
    /// value comes from the actual inspected environment, not this selector.
    scale_preset: Quiet<usize>,
    /// Which overrides the pane holds.
    overrides: Rc<Overrides>,
    /// The controls' placed rects (pane-local), for the rows' "auto" chips.
    placed: RefCell<Vec<Rect<openapp_geo::space::Local>>>,
    scroll: openapp_widgets::ScrollController,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,

    /// Child control widgets, before arena registration (drained in
    /// `register_children`). Declaration order == [`C_THEME`]..[`C_SCALE_SEG`].
    pending: Option<Vec<Box<dyn Widget>>>,
    /// Registered child ids, same order.
    child_ids: Vec<WidgetId>,
    /// Current owner allocation for local auto-chip geometry and native projection.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The scope-local effects (kept alive for the pane's life; dropping them
    /// disposes the request-emitting effects).
    _effects: Vec<EffectHandle>,
}

impl EnvironmentPane {
    fn scale_value(&self) -> String {
        devtools_bridge::window_environment(self.target).map_or_else(
            || "unavailable".to_string(),
            |env| format!("{}x", env.scale),
        )
    }
    /// Construct this pane for its explicitly declared inspected window.
    pub fn new(target: WindowId) -> Self {
        Self::for_window(target)
    }

    /// Construct an Environment pane whose bridge requests target `target`.
    ///
    /// Private for now — the single-window headless shell mounts
    /// [`Self::new`] (`WindowId::MAIN`). The real two-window product will target
    /// the INSPECTED window's id here; the parameter is threaded so that swap is
    /// a one-line change (framework unreleased, so no compat concern).
    fn for_window(target: WindowId) -> Self {
        let scroll = openapp_widgets::ScrollController::new();
        // Every control starts UNSET (card w5-128): the theme at "System", the
        // accessibility switches showing what the system says, the window
        // switches at the window's resting state, the scale at 1x.
        let system_prefs = AccessibilityPreferences::signal().peek();
        let theme = Quiet::new(THEME_SYSTEM);
        let reduce_motion = Quiet::new(system_prefs.reduce_motion);
        let contrast = Quiet::new(system_prefs.increase_contrast);
        let window_focused = Quiet::new(true);
        let occluded = Quiet::new(false);
        let power_paused = Quiet::new(false);
        let scale_preset = Quiet::new(SCALE_AUTO);
        let overrides: Rc<Overrides> = Rc::default();

        // The interactive controls, declaration order == the `C_*` indices.
        let theme_seg = segmented_control(theme.signal.clone())
            .segment(THEME_SYSTEM, "System")
            .segment(THEME_LIGHT, "Light")
            .segment(THEME_DARK, "Dark");
        // The row LABEL is painted by the pane (left of the row); the switch's
        // accessible NAME (for `find_by_label` + AT) is set separately so the
        // pill does not paint a second, redundant caption.
        let reduce_sw = switch(reduce_motion.signal.clone()).accessibility_label("Reduce motion");
        let contrast_sw = switch(contrast.signal.clone()).accessibility_label("Increase contrast");
        let focus_sw = switch(window_focused.signal.clone()).accessibility_label("Window focus");
        let occ_sw = switch(occluded.signal.clone()).accessibility_label("Occlusion");
        let power_sw = switch(power_paused.signal.clone()).accessibility_label("Power pause");
        let scale_seg = segmented_control(scale_preset.signal.clone())
            .segment(0usize, "1x")
            .segment(1usize, "2x")
            .segment(2usize, "3x");

        let pending: Vec<Box<dyn Widget>> = vec![
            Box::new(theme_seg),
            Box::new(reduce_sw),
            Box::new(contrast_sw),
            Box::new(focus_sw),
            Box::new(occ_sw),
            Box::new(power_sw),
            Box::new(scale_seg),
        ];

        // ─── Scope-local request-emitting effects (reactive-by-design) ───
        // Each answers the USER only: constructing the pane sends nothing.
        let mut effects = Vec::new();

        // System theme → an override of the inspected windows' theme, or (the
        // "System" segment) each window's own intent back.
        effects.push(theme.on_user(|v| {
            let theme = match v {
                THEME_LIGHT => Some(Box::new(Theme::light())),
                THEME_DARK => Some(Box::new(Theme::dark())),
                _ => None,
            };
            devtools_bridge::request(InspectRequest::SystemTheme(theme));
        }));
        // Reduce motion + increase contrast → ONE accessibility override over
        // the system's preferences (both feed one `AccessibilityPreferences`).
        let accessibility = {
            let (rm, ic, ov) = (
                reduce_motion.clone(),
                contrast.clone(),
                Rc::clone(&overrides),
            );
            Rc::new(move || {
                if !ov.accessibility.replace(true) {
                    ov.accessibility_base
                        .set(AccessibilityPreferences::signal().peek());
                }
                let mut prefs = ov.accessibility_base.get();
                prefs.reduce_motion = rm.signal.peek();
                prefs.increase_contrast = ic.signal.peek();
                devtools_bridge::request(InspectRequest::AccessibilityPrefs(Some(prefs)));
            })
        };
        for control in [&reduce_motion, &contrast] {
            let apply = Rc::clone(&accessibility);
            effects.push(control.on_user(move |_| apply()));
        }
        // Window focus → the production `FocusGained`/`FocusLost` path.
        {
            let ov = Rc::clone(&overrides);
            effects.push(window_focused.on_user(move |focused| {
                ov.focus.set(true);
                devtools_bridge::request(InspectRequest::WindowFocused {
                    window: target,
                    focused,
                });
            }));
        }
        // Occlusion → `Runtime::set_occluded`.
        {
            let ov = Rc::clone(&overrides);
            effects.push(occluded.on_user(move |occluded| {
                ov.occlusion.set(true);
                devtools_bridge::request(InspectRequest::Occluded {
                    window: target,
                    occluded,
                });
            }));
        }
        // Power pause → `Runtime::set_power_paused`.
        {
            let ov = Rc::clone(&overrides);
            effects.push(power_paused.on_user(move |paused| {
                ov.power.set(true);
                devtools_bridge::request(InspectRequest::PowerPaused {
                    window: target,
                    paused,
                });
            }));
        }
        // Preset segment → the device-scale pin (`set_headless_scale_factor`).
        {
            let ov = Rc::clone(&overrides);
            effects.push(scale_preset.on_user(move |preset| {
                ov.scale.set(true);
                devtools_bridge::request(InspectRequest::ScaleOverride {
                    window: target,
                    scale: Some(SCALE_PRESETS[preset.min(2)]),
                });
            }));
        }

        // On "auto" a row SHOWS the effective value, read live (card w5-128):
        // the system's accessibility preferences, and the inspected window's
        // published environment. A quiet write — showing is not choosing.
        {
            let (rm, ic, ov) = (
                reduce_motion.clone(),
                contrast.clone(),
                Rc::clone(&overrides),
            );
            effects.push(openapp_signals::guarded_root_effect(move || {
                let prefs = AccessibilityPreferences::signal().get();
                if !ov.accessibility.get() {
                    rm.set_quietly(prefs.reduce_motion);
                    ic.set_quietly(prefs.increase_contrast);
                }
            }));
        }
        {
            let (focus, occ, power, preset, ov) = (
                window_focused.clone(),
                occluded.clone(),
                power_paused.clone(),
                scale_preset.clone(),
                Rc::clone(&overrides),
            );
            effects.push(openapp_signals::guarded_root_effect(move || {
                let Some(env) = devtools_bridge::window_environment(target) else {
                    return;
                };
                if !ov.focus.get() {
                    focus.set_quietly(env.focused);
                }
                if !ov.occlusion.get() {
                    occ.set_quietly(env.occluded);
                }
                if !ov.power.get() {
                    power.set_quietly(env.power_paused);
                }
                if !ov.scale.get() {
                    preset.set_quietly(SCALE_AUTO);
                }
            }));
        }

        Self {
            target,
            theme,
            #[cfg(any(test, feature = "__test-support"))]
            reduce_motion,
            #[cfg(any(test, feature = "__test-support"))]
            contrast,
            #[cfg(any(test, feature = "__test-support"))]
            window_focused,
            #[cfg(any(test, feature = "__test-support"))]
            occluded,
            #[cfg(any(test, feature = "__test-support"))]
            power_paused,
            scale_preset,
            overrides,
            placed: RefCell::new(Vec::new()),
            scroll,
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
            pending: Some(pending),
            child_ids: Vec::new(),
            geometry_bounds: Default::default(),
            _effects: effects,
        }
    }

    /// The rect of row `row`'s "auto" chip, in the pane's CONTENT window
    /// coordinates (as painted, before the scroll translation): left of the
    /// row's placed control.
    fn chip_rect<S>(&self, bounds: Rect<S>, row: usize) -> Rect<S> {
        let x = self
            .placed
            .borrow()
            .get(row)
            .map_or(AUTO_CHIP_X, |control| {
                control.origin.x - CHIP_GAP - AUTO_CHIP_W
            });
        Rect {
            origin: Point::new(
                bounds.origin.x + x,
                bounds.origin.y + row_top(row) + (ROW_H - AUTO_CHIP_H) * 0.5,
            ),
            size: Size {
                width: AUTO_CHIP_W,
                height: AUTO_CHIP_H,
            },
        }
    }

    /// Whether row `row` holds no override (its "auto" chip is highlighted).
    fn row_unset(&self, row: usize) -> bool {
        let ov = &self.overrides;
        match row {
            C_REDUCE_MOTION | C_CONTRAST => !ov.accessibility.get(),
            C_FOCUS => !ov.focus.get(),
            C_OCCLUSION => !ov.occlusion.get(),
            C_POWER => !ov.power.get(),
            C_SCALE_SEG => self.scale_preset.signal.get() == SCALE_AUTO,
            _ => true,
        }
    }

    /// Clear row `row`'s override and give back what it overrode.
    /// The row then shows the effective value again through the
    /// pane's live mirrors (the system's preferences, the window's published
    /// environment).
    fn clear_row(&self, row: usize) {
        let ov = &self.overrides;
        match row {
            C_REDUCE_MOTION | C_CONTRAST => {
                let held = ov.accessibility.replace(false);
                if held {
                    devtools_bridge::request(InspectRequest::AccessibilityPrefs(None));
                }
            }
            // No request: the next real platform event is the truth.
            C_FOCUS => ov.focus.set(false),
            C_OCCLUSION => ov.occlusion.set(false),
            C_POWER => ov.power.set(false),
            C_SCALE_SEG => {
                let held = ov.scale.replace(false);
                if held {
                    devtools_bridge::request(InspectRequest::ScaleOverride {
                        window: self.target,
                        scale: None,
                    });
                }
            }
            _ => {}
        }
    }
}

/// The rows that carry an "auto" chip, with their labels (the theme's unset
/// state is its "System" segment instead).
const CHIP_ROWS: [(usize, &str); 6] = [
    (C_REDUCE_MOTION, "Reduce motion"),
    (C_CONTRAST, "Increase contrast"),
    (C_FOCUS, "Window focus"),
    (C_OCCLUSION, "Occlusion"),
    (C_POWER, "Power pause"),
    (C_SCALE_SEG, "Device scale"),
];

impl EnvironmentPane {
    /// Test-support: what row `row` shows — its control's value, and whether
    /// its "auto" is highlighted (no override) — on "auto" a
    /// row shows the EFFECTIVE value, read live.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    #[must_use]
    pub fn row_state_for_test(&self, row: &str) -> Option<(String, bool)> {
        let on = |b: bool| if b { "on" } else { "off" }.to_string();
        let index = match row {
            "System theme" => {
                return Some((
                    ["System", "Light", "Dark"][self.theme.signal.peek().min(2)].to_string(),
                    self.theme.signal.peek() == THEME_SYSTEM,
                ))
            }
            "Reduce motion" => {
                return Some((
                    on(self.reduce_motion.signal.peek()),
                    self.row_unset(C_REDUCE_MOTION),
                ))
            }
            "Increase contrast" => {
                return Some((on(self.contrast.signal.peek()), self.row_unset(C_CONTRAST)))
            }
            "Window focus" => {
                return Some((
                    on(self.window_focused.signal.peek()),
                    self.row_unset(C_FOCUS),
                ))
            }
            "Occlusion" => {
                return Some((on(self.occluded.signal.peek()), self.row_unset(C_OCCLUSION)))
            }
            "Power pause" => {
                return Some((on(self.power_paused.signal.peek()), self.row_unset(C_POWER)))
            }
            "Device scale" => C_SCALE_SEG,
            _ => return None,
        };
        Some((self.scale_value(), self.row_unset(index)))
    }

    /// Test-support: the rect (window-local, as last painted, after the pane's
    /// scroll) of the "auto" chip on the row labelled `row`, if that row has
    /// one — the "cleared" witnesses press it.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    #[must_use]
    pub fn auto_chip_rect_for_test(
        &self,
        row: &str,
        frame: &openapp_widget::Frame<'_>,
    ) -> Option<Rect<openapp_geo::space::Window>> {
        let (index, _) = CHIP_ROWS.iter().find(|(_, label)| *label == row)?;
        let mut chip = self.chip_rect(self.geometry_bounds.local()?, *index);
        chip.origin.y -= pane_offset(&self.scroll).y;
        let points = [
            chip.origin,
            Point::new(chip.origin.x + chip.size.width, chip.origin.y),
            Point::new(chip.origin.x, chip.origin.y + chip.size.height),
            Point::new(
                chip.origin.x + chip.size.width,
                chip.origin.y + chip.size.height,
            ),
        ];
        let native = points.map(|point| self.geometry_bounds.to_window(frame, point));
        let [Some(a), Some(b), Some(c), Some(d)] = native else {
            return None;
        };
        let left = a.x.min(b.x).min(c.x).min(d.x);
        let top = a.y.min(b.y).min(c.y).min(d.y);
        let right = a.x.max(b.x).max(c.x).max(d.x);
        let bottom = a.y.max(b.y).max(c.y).max(d.y);
        Some(Rect::new(left, top, right - left, bottom - top))
    }
}

/// Closing the tool gives back every override the pane still holds:
/// the theme each window's intent, the accessibility preferences the
/// system's, the device scale the window's own.
impl Drop for EnvironmentPane {
    fn drop(&mut self) {
        if self.theme.signal.peek() != THEME_SYSTEM {
            devtools_bridge::request(InspectRequest::SystemTheme(None));
        }
        if self.overrides.accessibility.get() {
            devtools_bridge::request(InspectRequest::AccessibilityPrefs(None));
        }
        if self.overrides.scale.get() {
            devtools_bridge::request(InspectRequest::ScaleOverride {
                window: self.target,
                scale: None,
            });
        }
    }
}

/// "auto" chip geometry: its size, its gap to the row's control, and the x
/// used before the controls are first placed.
const AUTO_CHIP_W: f32 = 44.0;
const AUTO_CHIP_H: f32 = 20.0;
const CHIP_GAP: f32 = 8.0;
const AUTO_CHIP_X: f32 = 120.0;

impl Renderable for EnvironmentPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Card surface + header + a "synced" dot.
        pane_kit::paint_pane_surface(ctx, bounds);
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        ctx.painter.translate(0.0, -pane_offset(&self.scroll).y);
        let header = Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: HEADER_H,
            },
        };
        pane_kit::header(ctx, header, "Environment", Some("live framework seams"));
        // "synced" dot at the right of the header band.
        ctx.painter.fill_circle(
            Point::new(
                bounds.origin.x + bounds.size.width - INSET - DOT_R,
                bounds.origin.y + HEADER_H * 0.5,
            ),
            DOT_R,
            &Paint::Solid(dp::SUCCESS),
        );

        // Section bands.
        let sec = |ctx: &mut PaintCtx<'_>, top: f32, label: &str| {
            pane_kit::section(
                ctx,
                Rect {
                    origin: Point::new(bounds.origin.x, bounds.origin.y + top),
                    size: Size {
                        width: bounds.size.width,
                        height: SEC_H,
                    },
                },
                label,
            );
        };
        sec(ctx, HEADER_H, "Appearance");
        sec(ctx, HEADER_H + SEC_H + 3.0 * ROW_H, "Window");

        // Row labels + per-row "synced" dots.
        let labels = [
            (C_THEME, "System theme"),
            (C_REDUCE_MOTION, "Reduce motion"),
            (C_CONTRAST, "Increase contrast"),
            (C_FOCUS, "Window focus"),
            (C_OCCLUSION, "Occlusion"),
            (C_POWER, "Power pause"),
            (C_SCALE_SEG, "Device scale"),
        ];
        for (child, label) in labels {
            let top = row_top(child);
            let row = Rect {
                origin: Point::new(bounds.origin.x, bounds.origin.y + top),
                size: Size {
                    width: bounds.size.width,
                    height: ROW_H,
                },
            };
            let scale_label;
            let label = if child == C_SCALE_SEG {
                scale_label = format!("{label} · {}", self.scale_value());
                scale_label.as_str()
            } else {
                label
            };
            pane_kit::toggle_row(ctx, row, label);
        }

        // Each overridable row's "auto" chip — highlighted while the row holds
        // no override (card w5-128).
        for (row, _) in CHIP_ROWS {
            let chip = self.chip_rect(bounds, row);
            pane_kit::paint_chip(ctx, chip, self.row_unset(row));
            crate::inner::pane_kit::chip_label(ctx, chip, "auto", dp::TEXT_PRIMARY);
        }
        ctx.painter.restore();
    }
}

impl Widget for EnvironmentPane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EnvironmentPane"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(pane_bar(
            pane_viewport(&self.scroll, openapp_widget::ScrollAxes::Vertical)
                .children()
                .extent(|_: &Self, _ctx, bounds| {
                    pane_extent(bounds, row_top(C_SCALE_SEG) + ROW_H + INSET)
                }),
            openapp_widget::ScrollbarMode::Always,
            |pane: &Self| &pane.bar_parts,
        ));
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn handle(&self, _ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        // w7-15b — the viewport keys are the declaration's `keyboard()`.
        if let UiEvent::MouseDown { pos, .. } = event {
            let bounds = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            let local_pos = self.geometry_bounds.to_local(*pos);
            let pos = &local_pos;
            let content_pos = Point::new(pos.x, pos.y + pane_offset(&self.scroll).y);
            if (bounds).contains(*pos) {
                if let Some((row, _)) = CHIP_ROWS
                    .iter()
                    .find(|(row, _)| (self.chip_rect(bounds, *row)).contains(content_pos))
                {
                    self.clear_row(*row);
                    return EventResult::Handled;
                }
            }
        }
        EventResult::Ignored
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.child_ids);
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child_ids.is_empty() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if self.child_ids.is_empty() {
            return None;
        }
        // `solved_children` zips 1:1 with `children()` (declaration order).
        let size_of = |i: usize| -> Size {
            solved_children
                .get(i)
                .map(|child| child.size)
                .unwrap_or(Size {
                    width: 0.0,
                    height: 0.0,
                })
        };
        let right = own_solved_size.width;
        let mut children: Vec<StructuralChildPlacement> = Vec::with_capacity(N_CHILDREN);
        let mut placed = Vec::with_capacity(N_CHILDREN);

        // Every control is right-aligned in its ROW, its height CLAMPED to the
        // row pitch. The in-flow reconcile solve stretches each child to the
        // container's full cross-axis extent (a switch comes back ~600px tall),
        // which would make its hit area + AX bounds span the whole pane and
        // swallow neighbouring rows' clicks — so the placed height is the row
        // height, not the (stretched) solved height. Width stays intrinsic.
        for (i, id) in self.child_ids.iter().enumerate() {
            let cs = size_of(i);
            let top = row_top(i);
            let h = cs.height.min(ROW_H);
            let x = right - INSET - cs.width;
            let y = top + (ROW_H - h) * 0.5;
            placed.push(Rect::new(x, y, cs.width, h));
            children.push(StructuralChildPlacement::new(
                *id,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
                    size: Size {
                        width: cs.width,
                        height: h,
                    },
                },
            ));
        }

        *self.placed.borrow_mut() = placed;
        // du-10 (V3) — defer OWN size to the parent SplitView's placement slot
        // (like SplitView itself) instead of pinning own_size to the full-window
        // layout result, so a narrow vertical split does not let this pane run
        // past the window bottom.
        Some(StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(pending) = self.pending.take() {
            for w in pending {
                let (id, _) = arena.insert_dyn(w);
                self.child_ids.push(id);
            }
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // The controls publish their own AX; the pane is a plain container.
        None
    }
}

/// A pane's scrolling body as a scroll viewport the runtime
/// drives and commits: the wheel, the gesture latch (`EdgePolicy::Chain`), the
/// extents (the declaration's `viewport` / `extent`) and — for a pane whose
/// controls are its children — the child translation and focus reveal are the
/// runtime's.
///
/// The viewport keys (PageUp / PageDown by the body height,
/// Home / End to the ends) are the engine's `keyboard()`, applied when the
/// pane's `handle` leaves the key `Ignored`.
pub(super) fn pane_viewport(
    scroll: &openapp_widgets::ScrollController,
    axes: openapp_widget::ScrollAxes,
) -> openapp_widget::ScrollViewport {
    openapp_widget::ScrollViewport::new(scroll, axes, openapp_widget::EdgePolicy::Chain).keyboard()
}

/// A pane declaration's bar: Interactive, per `mode`, in the pane's
/// Graphite parts ([`GraphiteBar`](crate::inner::chrome_fallback::GraphiteBar)).
/// The runtime paints it and owns its drag.
pub(crate) fn pane_bar<W: Widget>(
    declaration: openapp_widget::ScrollViewport,
    mode: openapp_widget::ScrollbarMode,
    parts: fn(&W) -> &crate::inner::chrome_fallback::GraphiteBar,
) -> openapp_widget::ScrollViewport {
    declaration
        .scrollbar(openapp_widget::ScrollbarKind::Interactive, mode)
        .track_part(move |pane: &W| &parts(pane).track)
        .thumb_part(move |pane: &W| &parts(pane).thumb)
}

/// A pane's painted content offset: the controller's offset clamped the way the
/// declaration clamps its children's translation (so ink and children agree
/// when the content shrinks under a scrolled view).
pub(super) fn pane_offset(
    scroll: &openapp_widgets::ScrollController,
) -> Point<openapp_geo::space::Content> {
    openapp_widget::clamp_scroll_offset(
        scroll.offset_signal().get(),
        scroll.content_size_signal().get(),
        scroll.viewport_size_signal().get(),
    )
}

/// A pane's content extent over `body`: `height` tall (at least the body), as
/// wide as the body.
pub(super) fn pane_extent<S>(body: Rect<S>, height: f32) -> Size {
    Size {
        width: body.size.width,
        height: height.max(body.size.height),
    }
}
