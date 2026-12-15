//! Seam witness — the `increase_contrast` / `reduce_transparency`
//! accessibility preferences ACTUALLY CHANGE RENDERED OUTPUT (the
//! deferral-audit closure: both flags were plumbed into
//! `AccessibilityPreferences::signal()` but had zero Theme /
//! paint consumers — nothing rendered differently).
//!
//! # The chain this file pins (the ingestion-edge consumer)
//!
//! ```text
//!   AccessibilityPreferences::signal()  (mock backend here)
//!        │  tracked read inside the subscribe_theme ingestion effect
//!        ▼
//!   Runtime::subscribe_theme effect:
//!        latest = theme_signal.get()
//!        prefs  = AccessibilityPreferences::signal().get()
//!        effective = latest.adapted_for_accessibility(&prefs)
//!        → ComputedStyle::from_theme(&effective)  (cascade write)
//!        → resolved Theme cell                    (PaintCtx::app_theme)
//!        ▼
//!   Runtime::paint → PaintCtx.theme → widget paint bodies
//! ```
//!
//! RED at pre-fix HEAD (behaviorally — this file compiles against
//! shipped API): firing the backend's change callback with
//! `increase_contrast = true` re-fired nothing and repainted nothing —
//! the canary observed the STOCK light background after the flip, and
//! the seed-path test observed stock instead of the high-contrast
//! backdrop.
//!
//! # Fixture notes
//!
//! - Singleton main-thread worker: `SignalRuntime` is `!Send` and
//!   thread-affine (the established `seam_d7_l3_*` pattern).
//! - `MockA11yBackend` drives deterministic preference flips through
//!   the SAME `AccessibilityBackend` seam production uses (the macOS
//!   NSWorkspace/NSUserDefaults observer feeds the identical callback).
//! - The registered `openapp_style::accessibility` reset runs at each test top: the prefs signal
//!   is process-global-per-thread and the worker is shared.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences, Theme,
};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ──────

use openapp_test_worker::on_main;

// ─── Mock accessibility backend ───────────────────────────────────────

/// Shared handle driving the mock backend: the current prefs value +
/// the captured change callback (installed by the style crate's signal
/// machinery — the SAME seam the production platform observer feeds).
/// The registered prefs-change callback slot.
type PrefsCallback = Rc<RefCell<Option<Box<dyn Fn(AccessibilityPreferences)>>>>;

#[derive(Clone, Default)]
struct MockA11yHandle {
    current: Rc<Cell<AccessibilityPreferences>>,
    callback: PrefsCallback,
}

impl MockA11yHandle {
    /// Flip the OS-side value and fire the captured change callback —
    /// exactly what the macOS observer does on a System Settings
    /// toggle.
    fn fire(&self, prefs: AccessibilityPreferences) {
        self.current.set(prefs);
        let cb = self.callback.borrow();
        let cb = cb
            .as_ref()
            .expect("style machinery must have installed the change callback");
        cb(prefs);
    }
}

struct MockA11yBackend {
    handle: MockA11yHandle,
}

impl AccessibilityBackend for MockA11yBackend {
    fn current(&self) -> AccessibilityPreferences {
        self.handle.current.get()
    }
    fn install_change_callback(&self, callback: Box<dyn Fn(AccessibilityPreferences)>) {
        *self.handle.callback.borrow_mut() = Some(callback);
    }
}

fn install_mock_backend(initial: AccessibilityPreferences) -> MockA11yHandle {
    let handle = MockA11yHandle::default();
    handle.current.set(initial);
    __test_support_install_backend(Box::new(MockA11yBackend {
        handle: handle.clone(),
    }));
    handle
}

fn prefs(increase_contrast: bool, reduce_transparency: bool) -> AccessibilityPreferences {
    let mut p = AccessibilityPreferences::default();
    p.increase_contrast = increase_contrast;
    p.reduce_transparency = reduce_transparency;
    p
}

// ─── CanaryWidget — per-paint theme observer (the d7-l3 shape) ────────

struct CanaryWidget {
    observed_bg: Rc<Cell<Color>>,
}

impl Renderable for CanaryWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let color = match ctx.theme.fill(ctx.app_theme()) {
            Paint::Solid(c) => c,
            other => unreachable!(
                "the cascade root's fill must be Paint::Solid post-cascade; got {other:?}"
            ),
        };
        self.observed_bg.set(color);
    }
}

impl Widget for CanaryWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CanaryWidget"
    }
}

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Build a runtime with a canary root subscribed to `theme`; returns
/// (runtime, observation cell).
fn canary_runtime(seed: u64, theme: Signal<Theme>) -> (Runtime, Rc<Cell<Color>>) {
    let observed = Rc::new(Cell::new(Color::rgba(0, 0, 0, 0)));
    let canary = CanaryWidget {
        observed_bg: Rc::clone(&observed),
    };
    let mut runtime = make_runtime(seed);
    let (root_id, _h) = runtime.arena_mut().insert(Box::new(canary));
    runtime.set_root(root_id);
    runtime.subscribe_theme(theme);
    SignalRuntime::flush();
    runtime.layout(Size {
        width: 200.0,
        height: 200.0,
    });
    (runtime, observed)
}

fn paint_once(runtime: &mut Runtime) {
    let mut spy = MockPainter::default();
    runtime.paint(&mut spy as &mut dyn Painter);
}

// ─── T1: a LIVE increase_contrast flip recolors the window ────────────

/// The deferral-closure core: with the app theme UNCHANGED, flipping
/// `increase_contrast` through the production backend seam re-cascades
/// and repaints — the canary observes the high-contrast backdrop
/// (`Theme::light().adapted_for_accessibility(hc).background`), not the
/// stock `#F5F5F7`.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=subscribe_theme ingestion effect tracks AccessibilityPreferences::signal and re-cascades adapted_for_accessibility output on a live prefs flip
#[test]
fn live_increase_contrast_flip_recolors_window_background() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = install_mock_backend(prefs(false, false));

            let signal: Signal<Theme> = Signal::new(Theme::light());
            let (mut runtime, observed) = canary_runtime(9101, signal);
            paint_once(&mut runtime);

            let stock = Theme::light().background;
            assert_eq!(
                observed.get(),
                stock,
                "pre-flip: all-off prefs must leave the stock light \
                 background untouched (identity adaptation)"
            );

            // ── The OS toggle: System Settings → Accessibility →
            //    Display → Increase contrast ─────────────────────────
            mock.fire(prefs(true, false));
            SignalRuntime::flush();
            paint_once(&mut runtime);

            let expected = Theme::light()
                .adapted_for_accessibility(&prefs(true, false))
                .background;
            assert_ne!(
                observed.get(),
                stock,
                "DEFERRAL-CLOSURE PIN: an increase_contrast flip MUST \
                 change the painted window background — pre-fix the two \
                 flags had zero paint consumers and this stayed stock"
            );
            assert_eq!(
                observed.get(),
                expected,
                "the post-flip background must be exactly the adapted \
                 theme's backdrop (roles adapted at the ingestion edge)"
            );

            // ── Toggle back off: the stock theme returns (the adapted
            //    value is derived state, never sticky) ────────────────
            mock.fire(prefs(false, false));
            SignalRuntime::flush();
            paint_once(&mut runtime);
            assert_eq!(
                observed.get(),
                stock,
                "toggling increase_contrast back off must restore the \
                 stock background (no sticky adaptation)"
            );
        });
    });
}

// ─── T2: seed path — app launched with high contrast already on ───────

/// Apps launched AFTER the user configured high contrast must render
/// high-contrast from the FIRST frame (the seed path — no change
/// callback involved).
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=subscribe_theme ingestion effect applies adapted_for_accessibility to the seeded prefs value on first fire
#[test]
fn seeded_increase_contrast_renders_high_contrast_first_frame() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let _mock = install_mock_backend(prefs(true, false));

            let signal: Signal<Theme> = Signal::new(Theme::light());
            let (mut runtime, observed) = canary_runtime(9102, signal);
            paint_once(&mut runtime);

            let expected = Theme::light()
                .adapted_for_accessibility(&prefs(true, false))
                .background;
            assert_eq!(
                observed.get(),
                expected,
                "an app launched with increase_contrast already ON must \
                 paint the high-contrast backdrop on its FIRST frame \
                 (seed path)"
            );
            assert_ne!(
                observed.get(),
                Theme::light().background,
                "the first frame must NOT be the stock background"
            );
        });
    });
}

// ─── T3: reduce_transparency opacifies a translucent app theme ────────

/// A custom app theme with a translucent window background becomes
/// fully opaque when the OS requests reduced transparency — through
/// the same live seam.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=reduce_transparency flip opacifies translucent role surfaces at the ingestion edge
#[test]
fn live_reduce_transparency_flip_opacifies_translucent_background() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = install_mock_backend(prefs(false, false));

            let mut translucent = Theme::light();
            translucent.background = Color::rgba(0xF5, 0xF5, 0xF7, 0x80);
            let signal: Signal<Theme> = Signal::new(translucent.clone());
            let (mut runtime, observed) = canary_runtime(9103, signal);
            paint_once(&mut runtime);

            assert_eq!(
                observed.get().a(),
                0x80,
                "pre-flip: the app's translucent background passes \
                 through untouched"
            );

            mock.fire(prefs(false, true));
            SignalRuntime::flush();
            paint_once(&mut runtime);

            assert_eq!(
                observed.get(),
                Color::rgba(0xF5, 0xF5, 0xF7, 0xFF),
                "DEFERRAL-CLOSURE PIN: a reduce_transparency flip must \
                 opacify the translucent window backdrop (same hue, \
                 alpha forced 0xFF)"
            );
        });
    });
}

// ─── T4: app theme changes COMPOSE with active prefs ──────────────────

/// With high contrast active, a LATER app-theme change (light → dark)
/// must still arrive adapted — the ingestion effect adapts EVERY
/// incoming theme, not just the one present at flip time.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=every subscribe_theme ingestion re-fire routes through adapted_for_accessibility with the live prefs value
#[test]
fn theme_change_while_high_contrast_active_stays_adapted() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = install_mock_backend(prefs(false, false));

            let signal: Signal<Theme> = Signal::new(Theme::light());
            let (mut runtime, observed) = canary_runtime(9104, signal.clone());
            paint_once(&mut runtime);

            mock.fire(prefs(true, false));
            SignalRuntime::flush();
            paint_once(&mut runtime);

            // Now the APP flips its theme to dark while HC is active.
            signal.set(Theme::dark());
            SignalRuntime::flush();
            paint_once(&mut runtime);

            let expected = Theme::dark()
                .adapted_for_accessibility(&prefs(true, false))
                .background;
            assert_eq!(
                observed.get(),
                expected,
                "an app theme change while high contrast is active must \
                 arrive ADAPTED (dark high-contrast backdrop), not stock \
                 dark — the ingestion effect adapts every incoming theme"
            );
        });
    });
}

// ─── T5: identical-prefs refires DEDUP (no spurious re-cascade) ───────

/// The C4 dedup guarantee at the ingestion edge, prefs-axis: re-firing
/// the SAME preference value (backends may re-deliver — e.g. the
/// workspace display-options notification fires for ANY of the three
/// booleans, including ones we ignore) must NOT re-dirty the window.
/// The style-side signal already dedups value-equal sets, and the
/// ingestion effect dedups on the ADAPTED theme — either layer alone
/// suffices; this pins the observable: no theme repaint is scheduled.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=value-equal prefs refire dedups at the ingestion edge (no theme_paint_dirty flip, no whole-window re-cascade)
#[test]
fn identical_prefs_refire_does_not_redirty_the_window() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = install_mock_backend(prefs(false, false));

            let signal: Signal<Theme> = Signal::new(Theme::light());
            let (mut runtime, _observed) = canary_runtime(9105, signal);
            paint_once(&mut runtime);

            // Drain the install-time dirty state so the assertions
            // below observe ONLY the refire's effect.
            let _ = runtime.consume_theme_paint_dirty();

            // Re-deliver the IDENTICAL all-off prefs value.
            mock.fire(prefs(false, false));
            SignalRuntime::flush();
            assert!(
                !runtime.has_pending_theme_repaint(),
                "a value-equal prefs re-delivery must dedup — no theme \
                 repaint may be scheduled (spurious whole-window \
                 re-cascades on every ignored OS notification would be \
                 a standing perf leak)"
            );

            // POSITIVE CONTROL in the same fixture: a GENUINE change
            // must flip the flag — proving the dedup assertion above
            // is not vacuously green because the wiring is dead.
            mock.fire(prefs(true, false));
            SignalRuntime::flush();
            assert!(
                runtime.has_pending_theme_repaint(),
                "positive control: a genuine increase_contrast flip \
                 must schedule a theme repaint"
            );
        });
    });
}

// ─── T6: a flip with NO visible effect dedups on the ADAPTED value ────

/// `reduce_transparency` over a theme it cannot change adapts to a
/// byte-identical theme (the opacify IDEMPOTENCE). The ingestion effect
/// dedups on ADAPTED values, so the flip must schedule NO repaint —
/// pinning that the dedup compares post-transform output, not the
/// prefs input (a prefs-input compare would re-cascade the whole
/// window for a no-op).
///
/// **GAPS G83 re-pin.** The fixture used to be the STOCK `Theme::light()`,
/// on the premise that every resting surface in it was already opaque. G83
/// relocated the menu family's translucent chrome washes onto `Theme::menu`
/// (the separator hairline is a resting chrome surface the adapter opacifies
/// by its own documented contract), so the stock theme is no longer a
/// visually-inert fixture — flipping the pref genuinely changes it, and a
/// repaint is CORRECT. The fixture is now the ALREADY-ADAPTED theme, which is
/// inert by idempotence; the contract under test (dedup on the adapted value,
/// not on the prefs input) is unchanged, and the positive control below still
/// proves the assertion is not vacuous.
// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=ingestion dedup compares the ADAPTED theme so a visually-inert prefs flip schedules no re-cascade
#[test]
fn visually_inert_prefs_flip_dedups_on_the_adapted_value() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = install_mock_backend(prefs(false, false));

            // The ALREADY-ADAPTED light theme: re-applying
            // reduce_transparency to it yields a byte-identical theme
            // (idempotence — pinned by behav_theme_accessibility_adapt's
            // idempotence arm), so the flip below is visually inert.
            let inert_fixture = Theme::light().adapted_for_accessibility(&prefs(false, true));
            let signal: Signal<Theme> = Signal::new(inert_fixture);
            let (mut runtime, observed) = canary_runtime(9106, signal);
            paint_once(&mut runtime);
            let stock = observed.get();
            let _ = runtime.consume_theme_paint_dirty();

            mock.fire(prefs(false, true));
            SignalRuntime::flush();
            assert!(
                !runtime.has_pending_theme_repaint(),
                "reduce_transparency over an ALREADY-ADAPTED theme is \
                 visually inert (idempotence) — the ingestion dedup (which \
                 compares ADAPTED values) must schedule no repaint"
            );
            paint_once(&mut runtime);
            assert_eq!(
                observed.get(),
                stock,
                "painted output must be unchanged after the inert flip"
            );

            // POSITIVE CONTROL: the same flag against a theme with a
            // genuinely translucent backdrop DOES re-dirty (the T3
            // fixture's behavior, re-pinned here against the dedup).
            let mut translucent = Theme::light();
            translucent.background = Color::rgba(0xF5, 0xF5, 0xF7, 0x80);
            let signal2: Signal<Theme> = Signal::new(translucent);
            let (mut runtime2, _observed2) = canary_runtime(9107, signal2);
            paint_once(&mut runtime2);
            let _ = runtime2.consume_theme_paint_dirty();
            mock.fire(prefs(false, false));
            SignalRuntime::flush();
            let _ = runtime2.consume_theme_paint_dirty();
            mock.fire(prefs(false, true));
            SignalRuntime::flush();
            assert!(
                runtime2.has_pending_theme_repaint(),
                "positive control: the same flag against a translucent \
                 backdrop genuinely changes the adapted theme and must \
                 schedule a repaint"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=palette-only accessibility callbacks re-cascade the live theme and deduplicate identical chosen colors
#[test]
fn chosen_palette_only_callback_repaints_and_identical_palette_deduplicates() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let mut p = prefs(true, false);
            p.chosen_system_colors = Some([
                [21, 35, 49],
                [231, 219, 207],
                [65, 77, 89],
                [199, 187, 175],
                [43, 109, 157],
                [241, 229, 217],
            ]);
            let mock = install_mock_backend(p);
            let theme = Signal::new(Theme::light());
            let (mut runtime, observed) = canary_runtime(9110, theme.clone());
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Color::rgb(21, 35, 49));
            let _ = runtime.consume_theme_paint_dirty();
            p.chosen_system_colors.as_mut().unwrap()[0] = [67, 79, 91];
            mock.fire(p);
            SignalRuntime::flush();
            assert!(runtime.has_pending_theme_repaint());
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Color::rgb(67, 79, 91));
            let _ = runtime.consume_theme_paint_dirty();
            mock.fire(p);
            SignalRuntime::flush();
            assert!(!runtime.has_pending_theme_repaint());
            theme.set(Theme::dark());
            SignalRuntime::flush();
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Color::rgb(67, 79, 91));
            p.increase_contrast = false;
            mock.fire(p);
            SignalRuntime::flush();
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Theme::dark().background);
        });
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=the production WidgetApp snapshot trampoline carries every chosen RGB tuple into the style signal and the runtime paint consumer
#[test]
fn production_accessibility_bridge_carries_chosen_system_palette_into_paint() {
    on_main(|| {
        use openapp_platform::accessibility::{
            deliver_snapshot_for_test, uninstall_change_observers, AccessibilityPreferencesSnapshot,
        };
        use openapp_widget::WidgetApp;
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        uninstall_change_observers();
        let scope = SignalScope::new();
        scope.run(|| {
            let app = WidgetApp::new(|| {
                WidgetApp::root(CanaryWidget {
                    observed_bg: Rc::new(Cell::new(Color::rgba(0, 0, 0, 0))),
                })
            });
            // The production bridge subscribes when the lazy system signal is first read.
            let system = AccessibilityPreferences::signal();
            let mut snapshot = AccessibilityPreferencesSnapshot {
                increase_contrast: true,
                chosen_system_colors: Some([
                    [21, 35, 49],
                    [231, 219, 207],
                    [65, 77, 89],
                    [199, 187, 175],
                    [43, 109, 157],
                    [241, 229, 217],
                ]),
                ..Default::default()
            };
            deliver_snapshot_for_test(snapshot);
            SignalRuntime::flush();
            assert_eq!(
                system.get().chosen_system_colors,
                snapshot.chosen_system_colors
            );
            let theme = Signal::new(Theme::light());
            let (mut runtime, observed) = canary_runtime(9111, theme);
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Color::rgb(21, 35, 49));
            snapshot.chosen_system_colors.as_mut().unwrap()[0] = [67, 79, 91];
            deliver_snapshot_for_test(snapshot);
            SignalRuntime::flush();
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Color::rgb(67, 79, 91));
            snapshot.increase_contrast = false;
            snapshot.chosen_system_colors = None;
            deliver_snapshot_for_test(snapshot);
            SignalRuntime::flush();
            paint_once(&mut runtime);
            assert_eq!(observed.get(), Theme::light().background);
            uninstall_change_observers();
            drop(app);
        });
        // The independent canary Runtime retires when scope.run returns.
        // Release its remaining scoped effects before resetting shared state.
        drop(scope);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
    });
}
