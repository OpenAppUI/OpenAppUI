//! Unit tests for [`openapp_widgets::ScrollController`]'s imperative methods.
//!
//! Five tests, gated under a `mod tests { }` block so the verbatim names
//! the P1.11 card pins (e.g. `tests::scroll_controller_new_initialises_zero`)
//! appear exactly in the `cargo test` output.
//!
//! ## Singleton-worker pattern
//!
//! `openapp-signals` enforces single-threaded access via a process-global
//! `OnceLock<ThreadId>` (per `crates/openapp-signals/src/runtime.rs`
//! lines 42–55, mirroring P0.3). `cargo test` spawns each `#[test]`
//! body on a fresh worker thread, so without serialization the second
//! test in this binary fails the debug-assert. We mirror the pattern
//! the signals crate itself uses for its in-source unit tests
//! (`crates/openapp-signals/src/runtime.rs` lines 271–340) — every test
//! body runs on a single worker thread shared across all `#[test]`s in
//! this binary, plus a `SignalScope::run` envelope so `Signal::new` is
//! always called inside an active scope (the debug contract).

#[cfg(test)]
mod tests {

    use openapp_geo::space::{Content, Point as SpacePoint};
    use openapp_geo::Size;
    type Point = SpacePoint<Content>;
    use openapp_signals::SignalScope;
    use openapp_widgets::ScrollController;

    /// Run `body` on the singleton worker thread inside a fresh
    /// [`SignalScope`]. Panics from `body` propagate back to the caller.
    fn run_in_scope<F>(body: F)
    where
        F: FnOnce(&ScrollController) + Send + 'static,
    {
        openapp_widgets_testkit::on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let c = ScrollController::new();
                body(&c);
            });
        })
    }

    #[test]
    fn scroll_controller_new_initialises_zero() {
        run_in_scope(|c| {
            assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
            assert_eq!(
                c.content_size_signal().get(),
                Size {
                    width: 0.0,
                    height: 0.0
                }
            );
            assert_eq!(
                c.viewport_size_signal().get(),
                Size {
                    width: 0.0,
                    height: 0.0
                }
            );
        });
    }

    #[test]
    fn scroll_by_clamps_to_content_minus_viewport() {
        run_in_scope(|c| {
            c.set_content_size_for_test(Size {
                width: 1000.0,
                height: 1000.0,
            });
            c.set_viewport_size_for_test(Size {
                width: 100.0,
                height: 100.0,
            });
            // Try to scroll way past the end — the result must clamp at
            // (content - viewport) = (900, 900).
            c.scroll_by(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(1500.0, 1500.0),
            );
            assert_eq!(c.offset_signal().get(), Point::new(900.0, 900.0));
        });
    }

    #[test]
    fn scroll_to_negative_clamps_to_zero() {
        run_in_scope(|c| {
            c.set_content_size_for_test(Size {
                width: 1000.0,
                height: 1000.0,
            });
            c.set_viewport_size_for_test(Size {
                width: 100.0,
                height: 100.0,
            });
            // Negative target — must clamp to (0, 0).
            c.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(-100.0, -50.0),
            );
            assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        });
    }

    #[test]
    fn scroll_to_top_resets_offset() {
        run_in_scope(|c| {
            c.set_content_size_for_test(Size {
                width: 1000.0,
                height: 1000.0,
            });
            c.set_viewport_size_for_test(Size {
                width: 100.0,
                height: 100.0,
            });
            // Move off the origin first.
            c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(50.0, 50.0));
            assert_eq!(c.offset_signal().get(), Point::new(50.0, 50.0));
            c.scroll_to_top();
            assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        });
    }

    #[test]
    fn scroll_to_bottom_sets_max_y() {
        run_in_scope(|c| {
            c.set_content_size_for_test(Size {
                width: 800.0,
                height: 1000.0,
            });
            c.set_viewport_size_for_test(Size {
                width: 800.0,
                height: 200.0,
            });
            c.scroll_to_bottom();
            // max_y = content.height - viewport.height = 800; x pins to 0.
            assert_eq!(c.offset_signal().get(), Point::new(0.0, 800.0));
        });
    }
}
