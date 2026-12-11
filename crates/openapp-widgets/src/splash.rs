//! [`SplashScreen`] — a chromeless, always-on-top startup window that the app
//! dismisses programmatically.
//!
//! This module is **pure composition** over the already-shipped platform window
//! substrate — it adds NO new mechanism, NO new dependency, and ZERO
//! `openapp-platform` production edit:
//!
//! - [`splash_screen`] takes a body [`Widget`] and returns a [`SplashScreen`]
//!   builder (the PUBLIC-WIDGET idiom: consuming → `Self`).
//! - [`SplashScreen::show`] builds a [`WindowConfig`] with
//!   `.chrome(WindowChrome::None)` (chromeless: drives
//!   `effective_decorations() == false`) + `.always_on_top(true)` (the
//!   splash/palette window level) + the size [`splash_screen`] takes and
//!   the explicit `.position()`,
//!   then routes it through the production deferred-open path
//!   [`WindowHandle::open`] — the SAME path the DevTools window builder uses
//!   (`openapp-devtools/src/inner/window.rs:817-824`). It returns a
//!   [`SplashHandle`].
//! - [`SplashHandle::dismiss`] consumes the handle and calls
//!   [`WindowHandle::close`], which enqueues a `CloseRequest` onto the
//!   per-thread deferred-CLOSE channel the runtime drains.
//!
//! # Why `openapp-widgets` (NOT `openapp-platform`)
//!
//! [`splash_screen`] takes a `Widget` body, but `openapp-platform` has no
//! dependency on `openapp-widget`, so the [`Widget`] trait is unreachable from
//! the platform layer. `openapp-widgets` depends on BOTH `openapp-platform`
//! and `openapp-widget`, so the splash builder homes here (the DevTools
//! window-builder precedent, which also lives above the platform layer).
//!
//! # Chromelessness is NOT new code
//!
//! `WindowChrome::None` (`openapp-platform/src/window.rs:81-82`, doc-comment
//! names "splash screens") → `WindowConfig::effective_decorations()` returns
//! `false` (`window.rs:329`) → `build_attributes` applies
//! `.with_decorations(config.effective_decorations())` (`app.rs:731`).
//! Always-on-top threads through `.with_window_level(WindowLevel::AlwaysOnTop)`
//! (`app.rs:761`); position through `.with_position(...)` (`app.rs:749`). All
//! `WindowConfig` fields are already threaded into winit — this module composes
//! them.
//!
//! # Static body — REACTIVE-SWAP P0-safe
//!
//! A splash is shown then dismissed, so its body is a **static** [`Widget`].
//! It is NOT a `dynamic()` / `show` / `crossfade` reactive-swap node — those
//! are DEAD on the real prod mount path (the react-gap P0 fence). On
//! [`SplashScreen::show`], the body is handed to the framework with the open
//! request, keyed on the opened [`WindowId`]; when the platform creates that
//! window, `WidgetApp` mounts the body as the window's own (the DevTools
//! window precedent). The app writes no routing: an app without a per-window
//! body still shows the splash, and an app's per-window body is never asked
//! for the splash window.
use openapp_geo::{Point, Size};
use openapp_platform::{PlatformError, WindowChrome, WindowConfig, WindowHandle, WindowId};
use openapp_widget::Widget;

/// A placement declaration resolved against the final size at the open boundary.
enum SplashPlacement {
    Automatic,
    Position(Point),
    Centered(Size),
}
impl SplashPlacement {
    /// Resolve one final placement; nonfinite centering still falls back to the OS.
    fn resolve(self, size: Size) -> Option<Point> {
        match self {
            Self::Automatic => None,
            Self::Position(point) => Some(point),
            Self::Centered(screen) => {
                let x = ((screen.width - size.width) / 2.0).max(0.0);
                let y = ((screen.height - size.height) / 2.0).max(0.0);
                if x.is_finite() && y.is_finite() {
                    Some(Point::new(x, y))
                } else {
                    None
                }
            }
        }
    }
}

/// A chromeless, always-on-top, programmatically-dismissed startup window
/// builder. Construct it with [`splash_screen`], tune the
/// window geometry with the consuming `→ Self` builders, then open it with
/// [`SplashScreen::show`].
///
/// ```ignore
/// use openapp::prelude::*;
///
/// let handle = splash_screen(my_splash_body, Size { width: 640.0, height: 480.0 })
///     .centered_in(Size { width: 1920.0, height: 1080.0 })
///     .show()?;
/// // ... app finished booting ...
/// handle.dismiss();
/// ```
pub struct SplashScreen {
    /// The static body mounted for the opened splash window (REACTIVE-SWAP
    /// P0-safe — handed to the framework with the open request, never a
    /// reactive node).
    content: Box<dyn Widget>,
    /// The splash window size.
    size: Size,
    /// One placement declaration; centering consumes the final window size.
    placement: SplashPlacement,
    /// Whether the window is transparent (composited over the desktop).
    transparent: bool,
    /// Whether the window floats above ordinary app windows. Defaults to
    /// `true` (the splash/palette window level).
    always_on_top: bool,
}

/// The dismissable handle returned by [`SplashScreen::show`]. Holds the live
/// [`WindowHandle`] for the opened splash window; [`SplashHandle::dismiss`]
/// consumes it and closes the window.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct SplashHandle {
    /// The opened splash window id (resolves synchronously even though the OS
    /// window materializes on the next event-loop tick — see
    /// [`WindowHandle::open`]).
    id: WindowId,
    /// The live platform handle for the splash window. `Option` so BOTH
    /// [`SplashHandle::dismiss`] and `impl Drop` can `take()` it to call the
    /// consuming [`WindowHandle::close`] exactly once: `dismiss` takes it
    /// explicitly; `Drop` (the fire-and-forget / panic-unwind fallback) takes
    /// whatever remains. After either runs, the slot is `None` so the close is
    /// never enqueued twice (hunt #25).
    handle: Option<WindowHandle>,
}

/// Construct a [`SplashScreen`] over a static body [`Widget`] in a window of
/// `size` logical pixels (the PUBLIC-WIDGET consuming-builder idiom). Place it
/// with the `SplashScreen` builders, then call [`SplashScreen::show`].
///
/// The size is part of the call that makes the splash: a splash window has
/// no chrome to resize it by, and the body is not measured before the window
/// opens.
///
/// # Panics
///
/// When either dimension of `size` is not finite or is not positive.
pub fn splash_screen(content: impl Widget + 'static, size: Size) -> SplashScreen {
    assert!(
        size.width.is_finite() && size.width > 0.0 && size.height.is_finite() && size.height > 0.0,
        "splash_screen: the window size must be finite and positive, got {}x{}",
        size.width,
        size.height
    );
    SplashScreen {
        content: content.into_boxed_widget(),
        size,
        placement: SplashPlacement::Automatic,
        transparent: false,
        // Splash/palette windows float above ordinary app windows by default.
        always_on_top: true,
    }
}

impl SplashScreen {
    /// Set the explicit splash window origin (top-left, in logical pixels).
    pub fn position(mut self, pos: Point) -> Self {
        self.placement = SplashPlacement::Position(pos);
        self
    }

    /// Center the splash within a **caller-supplied** screen size: the caller
    /// passes the screen size, and open resolves `(screen − final splash) / 2`
    /// (clamped at 0), independent of the size/centering builder order. The
    /// splash does not center itself on the OS screen automatically.
    ///
    /// FINITIZE (hunt #26): `+INFINITY.max(0.0) == +INFINITY` survives, so a
    /// non-finite `screen_size` would otherwise leak an infinite origin into
    /// `WindowConfig.position` (then into winit's `with_position`). If either
    /// derived coordinate is non-finite we treat the centering as "let the OS
    /// pick" — exactly the un-positioned default. Finite
    /// derived coords keep the `.max(0.0)` floor as before. (`NaN.max(0.0)` is
    /// already absorbed to `0.0`, but a derived `NaN` from e.g. `INF - INF`
    /// would slip past the `.max` as `NaN`; the `is_finite` guard catches that
    /// case too — the SSOT is "finite derived origin or None".)
    pub fn centered_in(mut self, screen_size: Size) -> Self {
        self.placement = SplashPlacement::Centered(screen_size);
        self
    }

    /// Set whether the splash window is transparent.
    pub fn transparent(mut self, t: bool) -> Self {
        self.transparent = t;
        self
    }

    /// Set whether the splash window floats above ordinary app windows.
    /// Defaults to `true`.
    pub fn always_on_top(mut self, a: bool) -> Self {
        self.always_on_top = a;
        self
    }

    /// Open the chromeless, always-on-top, positioned splash window through the
    /// production deferred-open path and return a [`SplashHandle`].
    ///
    /// Builds `WindowConfig::default().chrome(WindowChrome::None)
    /// .always_on_top(true).size(..).position(..)` then routes it through
    /// [`WindowHandle::open`] (the same production enqueue the DevTools window
    /// builder uses). The window mounts the static body when it is created;
    /// the app routes nothing.
    ///
    /// Returns the [`PlatformError`] from [`WindowHandle::open`] (e.g.
    /// `RuntimeNotStarted` if no dispatcher is bound on this thread).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn show(self) -> Result<SplashHandle, PlatformError> {
        let mut config = WindowConfig::default()
            // Chromeless: drives `effective_decorations() == false`
            // (window.rs:329-333). Reverting this back to the Default
            // (decorated) chrome is the card's AP#18 revert-replay arm.
            .chrome(WindowChrome::None)
            // The splash/palette window level — `true` is the policy default
            // (a splash floats above ordinary app windows).
            .always_on_top(true)
            .transparent(self.transparent)
            .size(self.size);
        // Honor an explicit `.always_on_top(false)` demotion (rare — the splash
        // policy default is to float). Threaded through the SAME builder so the
        // override reaches winit's `with_window_level`.
        if !self.always_on_top {
            config = config.always_on_top(false);
        }
        if let Some(origin) = self.placement.resolve(self.size) {
            config = config.position(origin);
        }

        // The PRODUCTION deferred-open path — the genuine enqueue the runtime
        // drains in `about_to_wait` (NOT a fabricated handle). Mirrors
        // openapp-devtools/src/inner/window.rs:824.
        let handle = WindowHandle::open(config)?;
        let id = handle.id();

        // Hand the static body over with the open request: the window mounts
        // it when it is created (REACTIVE-SWAP P0-safe — no reactive node).
        openapp_widget::park_window_body(id, self.content);

        Ok(SplashHandle {
            id,
            handle: Some(handle),
        })
    }
}

impl SplashHandle {
    /// The opened splash window's id.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Dismiss the splash window. Consumes the handle and calls
    /// [`WindowHandle::close`], which enqueues a `CloseRequest` onto the
    /// per-thread deferred-CLOSE channel the runtime drains on the next
    /// `about_to_wait` tick (`openapp-platform/src/window.rs:618-631`). Also
    /// drops the static body if the window has not mounted it yet
    /// (idempotent: the window normally mounted it when it was created).
    ///
    /// This shares the SAME self-clean path as `impl Drop` (`take`-and-close),
    /// so the subsequent `Drop` of the consumed handle is a no-op — the close
    /// is enqueued exactly once (hunt #25).
    pub fn dismiss(mut self) {
        self.self_clean();
    }

    /// Drop the not-yet-mounted static body for this window AND enqueue the
    /// deferred close, exactly once. Idempotent: re-running it (e.g. `Drop`
    /// after `dismiss`) finds no body left and the handle slot already `None`
    /// (no second close enqueued). Shared by [`SplashHandle::dismiss`] and
    /// `impl Drop` (hunt #25).
    #[cfg_attr(debug_assertions, inline(never))]
    fn self_clean(&mut self) {
        openapp_widget::discard_parked_window_body(self.id);
        if let Some(handle) = self.handle.take() {
            WindowHandle::close(handle);
        }
    }
}

/// Hunt #25 — a `SplashHandle` dropped WITHOUT `dismiss()` (the fire-and-forget
/// pattern, or an unwind) must NOT leak its not-yet-mounted body and
/// should not leave the window dangling open. `Drop` runs the SAME `self_clean`
/// path `dismiss` does: it removes the parked body and enqueues the deferred
/// close. If `dismiss` already ran, `self_clean` is a no-op (the body is gone
/// and the handle slot is `None`), so the close is enqueued exactly once.
impl Drop for SplashHandle {
    fn drop(&mut self) {
        self.self_clean();
    }
}

#[cfg(test)]
mod tests {
    //! Curated PURE-COMPUTE unit tests for the hunt #26 finitize SSOT in
    //! [`SplashScreen::centered_in`]. These touch ONLY f32 arithmetic +
    //! `Option<Point>` (no skia FFI, no threads, no FS, no deferred queue), so
    //! they are the curated `cargo miri test -p openapp-widgets --lib splash`
    //! target. (The behavioral observables — drained
    //! `WindowConfig.position` + parked-body conservation — live in the
    //! integration witness, which links skia and is NOT a miri target.)
    use super::*;

    /// The derived origin for a splash of `splash` centered in `screen`,
    /// resolved from the final declaration (the pure-compute observable).
    fn centered_origin(screen: Size, splash: Size) -> Option<Point> {
        // The finitize recipe resolves at open, after both builders are
        // known.
        let built = crate::splash::splash_screen(crate::spacer(), splash).centered_in(screen);
        built.placement.resolve(built.size)
    }

    const SPLASH: Size = Size {
        width: 640.0,
        height: 480.0,
    };

    #[test]
    fn centered_in_finite_screen_centers() {
        let origin = centered_origin(
            Size {
                width: 1920.0,
                height: 1080.0,
            },
            SPLASH,
        );
        assert_eq!(origin, Some(Point::new(640.0, 300.0)));
    }

    #[test]
    fn centered_in_splash_larger_than_screen_clamps_to_zero() {
        let origin = centered_origin(
            Size {
                width: 100.0,
                height: 100.0,
            },
            SPLASH,
        );
        assert_eq!(origin, Some(Point::new(0.0, 0.0)));
    }

    #[test]
    fn centered_in_infinite_screen_is_none() {
        // +INFINITY survives `.max(0.0)`; the finitize SSOT must drop it to None.
        let origin = centered_origin(
            Size {
                width: f32::INFINITY,
                height: f32::INFINITY,
            },
            SPLASH,
        );
        assert_eq!(origin, None);
    }

    #[test]
    fn centered_in_one_axis_infinite_is_none() {
        // A single non-finite derived axis poisons the whole origin → None
        // (the un-positioned default — never a half-infinite Point).
        let origin = centered_origin(
            Size {
                width: f32::INFINITY,
                height: 1080.0,
            },
            SPLASH,
        );
        assert_eq!(origin, None);
    }

    #[test]
    fn centered_in_nan_screen_is_finite_or_none() {
        // `NaN.max(0.0) == 0.0` so a NaN screen yields a finite (0,0)-ish
        // origin via the pre-existing `.max` — the SSOT keeps it (never NaN).
        let origin = centered_origin(
            Size {
                width: f32::NAN,
                height: f32::NAN,
            },
            SPLASH,
        );
        match origin {
            None => {}
            Some(p) => {
                assert!(p.x.is_finite() && p.y.is_finite());
                assert!(p.x >= 0.0 && p.y >= 0.0);
            }
        }
    }

    #[test]
    fn centered_in_inf_minus_inf_nan_is_finite_or_none() {
        // screen == splash == +INF → (INF - INF)/2 == NaN; `.max(0.0)` keeps
        // NaN; the is_finite guard must still produce None (not a NaN Point).
        // `splash_screen` refuses an infinite window size, so the resolver is
        // driven directly with the pair.
        let infinite = Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        };
        let origin = SplashPlacement::Centered(infinite).resolve(infinite);
        match origin {
            None => {}
            Some(p) => assert!(p.x.is_finite() && p.y.is_finite()),
        }
    }
}
