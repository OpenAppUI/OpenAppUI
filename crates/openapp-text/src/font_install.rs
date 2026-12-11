//! App-wide font-collection install (G117).
//!
//! # The gap this closes
//!
//! [`crate::TextLayoutEngine::with_font_collection`] + [`crate::FontCollection::register_font`]
//! existed but had ZERO production callers: every widget text path
//! builds [`crate::TextLayoutEngine::new`], which shapes against Skia's bare
//! default `FontMgr`. An app that bundles a face (say Carlito, the
//! metric-compatible Calibri stand-in) could register it into a
//! [`crate::FontCollection`] but had no way to make the LIVE editor consult
//! that collection — so the on-screen page and a PDF export driven from the
//! app's own collection disagreed on which font a family name resolves to,
//! and therefore on line breaks.
//!
//! # What this module installs
//!
//! A **process-thread-local** app-wide [`crate::FontCollection`], consulted by
//! every [`crate::TextLayoutEngine::new`] (and every
//! `LaidOutParagraph::from_simple_string*` read-only path). Once installed,
//! naming a bundled / aliased family in [`crate::TextStyle::font_family`]
//! shapes against the installed face across EVERY text tier — Text,
//! TextField/TextArea, RichDocArea, menus — and the widget-side measure memo,
//! which builds its engines through `new()`, sees the same faces.
//!
//! # Why thread-local, not process-global
//!
//! Skia's shaping types (`skia_safe::Typeface`,
//! `skia_safe::textlayout::FontCollection`) are `RCHandle`s — `ConditionallySend`,
//! **not** `Send + Sync` — so they cannot live in a `static` shared across
//! threads. The render model is single-threaded and thread-affine;
//! the existing default-collection caches (`layout.rs`, `paragraph.rs`) are
//! already `thread_local!` for exactly this reason. The app installs on its
//! main/render thread at startup and every layout runs there, so a thread-local
//! install reaches every text tier. (A worker thread that shapes independently
//! would install its own; that is the sound behaviour for `!Send` faces.)
//!
//! # Late installs are honoured — the install generation
//!
//! An install is **no longer refused after the first layout**. The earlier
//! design latched [`LAYOUT_STARTED`] on the first shape and turned any later
//! [`install_font_collection`] into a logged no-op, so the umbrella's own
//! documented chain `WidgetApp::new(body).with_font_collection(fc).run()` was a
//! guaranteed no-op whenever the eager build closure shaped ANY text before the
//! builder ran (consumer gap G122): the build walks the body through
//! `WidgetArena::insert_dyn`, and the first `TextLayoutEngine::new()` it reaches
//! closed the install window. Ordering was load-bearing, and the documented
//! order lost the race.
//!
//! There is no refusal: a honoured install bumps a thread-local
//! **install generation** ([`font_install_generation`]). The widget-side
//! measure memo (`openapp-widgets/src/measure_memo.rs`) — which caches
//! `(content, style, width, options) -> Size` and is **not owned by this
//! crate**, so its key cannot carry a collection identity from here — reads
//! that generation and clears its table whenever it changes, so a measurement
//! stored under the previous face is never served after a face-changing
//! install (the straddle the old refusal prevented is now prevented by
//! invalidation instead). Every fresh `TextLayoutEngine::new()` already
//! consults the currently-installed collection, so the shaping path itself
//! needs no generation.
//!
//! Installing at startup — before the first layout, as the umbrella's
//! `WidgetApp::with_font_collection` does from the builder chain — remains the
//! recommended shape (it is the cheapest and avoids re-measuring an
//! already-laid-out tree), but it is no longer *required* for the install to
//! take effect.

use std::cell::{Cell, RefCell};

thread_local! {
    /// The installed app-wide collection, derived once at install time to a
    /// Skia textlayout collection (bundled faces + aliases on the asset font
    /// manager). `None` until an app installs one; every `new()` clones it
    /// (a cheap Skia refcount bump).
    static INSTALLED: RefCell<Option<crate::fonts::ShaperFonts>> =
        const { RefCell::new(None) };
    /// Latched `true` by the first [`installed_collection`] call (i.e. the
    /// first `TextLayoutEngine::new()` / `from_simple_string*` shape).
    ///
    /// This does not gate [`install_font_collection`] — a late
    /// install is honoured (the memo is invalidated via the install
    /// generation instead). The latch is kept purely as observability for the
    /// G117/G122 witnesses, which assert they are exercising the
    /// post-first-layout install path.
    static LAYOUT_STARTED: Cell<bool> = const { Cell::new(false) };
    /// The install generation on this thread — bumped by every HONOURED
    /// [`install_font_collection`]. `0` until the first install. Read by the
    /// widget-side measure memo (via [`font_install_generation`]) to detect a
    /// face-changing install and drop its stale entries.
    static INSTALL_GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// Install `fc` as the app-wide font collection consulted by every subsequent
/// [`crate::TextLayoutEngine::new`] (and read-only `from_simple_string*` path).
///
/// After installation, naming a bundled ([`crate::FontCollection::register_font`])
/// or aliased ([`crate::FontCollection::set_family_alias`]) family in
/// [`crate::TextStyle::font_family`] shapes against the installed face across
/// every text tier, and the collection's fallback chains
/// ([`crate::FontCollection::set_fallback_chain`],
/// [`crate::FontCollection::set_default_fallback`]) and locale apply to every
/// tier's text.
///
/// Returns `true` iff the install took effect. It is a **no-op** (returns
/// `false`) only when `fc` carries nothing the shaper would consult (no bundled
/// faces, no resolvable aliases and no fallback chain) — there is nothing to
/// install.
///
/// **Late installs are honoured.** A call after the first layout is not
/// refused: it installs the collection and bumps the thread-local
/// [`font_install_generation`], which the widget-side measure memo reads to
/// drop any measurement it cached under the previous face. A fresh
/// `TextLayoutEngine::new()` always consults the newly-installed collection, so
/// the documented chain `WidgetApp::new(body).with_font_collection(fc).run()`
/// takes effect even though the eager build closure has already shaped text
/// (consumer gap G122). Installing at startup — before the first layout, as the
/// umbrella `WidgetApp::with_font_collection` does — is still cheapest (it
/// avoids re-measuring an already-laid-out tree), but is no longer required for
/// the install to be seen.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_font_collection(fc: &crate::FontCollection) -> bool {
    // A collection with a fallback policy but no faces installs over the
    // faces a thread shapes with when nothing is installed: the install
    // replaces whatever was installed before.
    match crate::fonts::shaper_fonts(fc, uninstalled_faces) {
        Some(collection) => {
            INSTALLED.with(|slot| *slot.borrow_mut() = Some(collection));
            // D8: bump the install generation so the widget measure memo (which
            // does not own this collection and cannot key on its identity) drops
            // any entry it cached under the previous face. Saturating so a
            // pathological re-install loop can never wrap to a stale value.
            INSTALL_GENERATION.with(|g| g.set(g.get().saturating_add(1)));
            true
        }
        None => {
            // No bundled face, no resolvable alias and no fallback chain:
            // nothing to install. Leave the default path in effect (not an error).
            false
        }
    }
}

/// The faces a thread shapes with when nothing is installed: the host font
/// manager, and in test builds the bundled test collection unless
/// `OPENAPP_TEST_FONT=system` opts the process out (see `test_font`). A
/// faceless install (a fallback policy alone) shapes over these, so it keeps
/// the font world a test process measures in rather than trading the bundled
/// faces for the host's.
fn uninstalled_faces() -> skia_safe::textlayout::FontCollection {
    #[cfg(any(test, feature = "__test-support"))]
    if crate::test_font::TestFontMode::current() == crate::test_font::TestFontMode::Bundled {
        if let Some(bundled) = crate::fonts::shaper_fonts(
            &crate::test_font::test_font_collection(),
            crate::fonts::system_collection,
        ) {
            return bundled.skia;
        }
    }
    crate::fonts::system_collection()
}

/// The install generation on the calling thread — `0` until the first honoured
/// [`install_font_collection`], then bumped by one on every honoured install
/// (saturating).
///
/// The widget-side measure memo (`openapp-widgets`) reads this to detect a
/// face-changing install: when the value it last saw differs from the current
/// one it clears its `(content, style, width, options) -> Size` table, so a
/// measurement cached under the previous font collection is never served after
/// a late install. Cheap: a single thread-local read.
#[cfg_attr(debug_assertions, inline(never))]
pub fn font_install_generation() -> u64 {
    INSTALL_GENERATION.with(|g| g.get())
}

/// The app-wide collection every shaping entry point consults, or `None` when
/// none is installed. Latches [`LAYOUT_STARTED`] (freezing further installs) on
/// every call, so the FIRST shape — whichever tier reaches it — closes the
/// install window.
///
/// Returns a clone (a cheap Skia refcount bump) so each engine owns its handle.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn installed_collection() -> Option<crate::fonts::ShaperFonts> {
    // Test builds (dev-05b / linux-port ldev-04): a thread that reaches its
    // first layout with nothing installed gets the bundled test collection,
    // unless `OPENAPP_TEST_FONT=system` opts the process out — see `test_font`.
    // It does NOT bump the install generation: nothing has been shaped on this
    // thread yet (this IS the first shape), so no measurement can have been
    // cached under another face. Bumping here would invalidate every widget's
    // first measure-memo entry mid-measure (the memo reads the generation
    // before it shapes).
    #[cfg(any(test, feature = "__test-support"))]
    if crate::test_font::TestFontMode::current() == crate::test_font::TestFontMode::Bundled
        && INSTALLED.with(|slot| slot.borrow().is_none())
    {
        if let Some(collection) = crate::fonts::shaper_fonts(
            &crate::test_font::test_font_collection(),
            crate::fonts::system_collection,
        ) {
            INSTALLED.with(|slot| *slot.borrow_mut() = Some(collection));
        }
    }
    LAYOUT_STARTED.with(|f| f.set(true));
    INSTALLED.with(|slot| slot.borrow().clone())
}

/// Test-support: whether a layout has started (a shape has run) on this thread.
/// This closes no install window (late installs are honoured);
/// the G117/G122 witnesses read it only to assert they are exercising the
/// post-first-layout install path.
#[cfg(any(test, feature = "__test-support"))]
pub fn layout_started_for_test() -> bool {
    LAYOUT_STARTED.with(|f| f.get())
}

/// Test-support: clear the installed collection, the layout-started latch, AND
/// the install generation on this thread, so a test can drive the install seam
/// from a known-clean state. (Under `cargo nextest` each test runs in its own
/// process, so cross-test leakage does not occur; this exists for `cargo test`
/// / doctest sharing and for tests that assert both the pre- and post-install
/// states.)
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_installed_font_collection_for_test() {
    INSTALLED.with(|slot| *slot.borrow_mut() = None);
    LAYOUT_STARTED.with(|f| f.set(false));
    INSTALL_GENERATION.with(|g| g.set(0));
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_text::font_install",
        Affinity::OwnerThread,
        &[
            "openapp_text::font_install::INSTALLED",
            "openapp_text::font_install::LAYOUT_STARTED",
            "openapp_text::font_install::INSTALL_GENERATION",
        ],
        reset_installed_font_collection_for_test,
    ))
}

#[cfg(all(test, feature = "skia"))]
#[test]
fn w606_registered_font_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        INSTALLED.with(|c| {
            *c.borrow_mut() = Some(crate::fonts::ShaperFonts {
                skia: skia_safe::textlayout::FontCollection::new(),
                fallback: None,
            })
        });
        LAYOUT_STARTED.with(|c| c.set(true));
        INSTALL_GENERATION.with(|c| c.set(23));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_text::font_install"])
            .unwrap();
        assert!(INSTALLED.with(|c| c.borrow().is_none()));
        assert!(!LAYOUT_STARTED.with(|c| c.get()));
        assert_eq!(INSTALL_GENERATION.with(|c| c.get()), 0);
    });
}
