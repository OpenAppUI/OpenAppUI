//! SPEC (COVERAGE SEAM — RETARGETED TO THE LIVE PATH at p5i18n-05) — Phase 5.0-i18n
//! entry **C2** (translator; the ordered multi-root bundle-priority path of
//! `FluentTranslator`). Pins the I18N.md:109 contract: through the INSTALLED translator,
//! a key present in BOTH the app root AND a crate-shipped root resolves to the **app**
//! root's string (highest-priority-wins), while a **crate-only** key (the
//! DatePicker-"Today" third-party-widget scenario) still resolves from the crate root.
//!
//! ── Retarget note (p5i18n-05) ────────────────────────────────────────────────────────
//!
//! At plan time this file was a GREEN coverage seam (`is_red = false`) gating on a LOCAL
//! oracle (`resolve_over_ordered_roots` over `const BundleRoot`s) — because the production
//! surface (`FluentTranslator::from_roots`, `install_translator`, `tr`, `TranslationArgs`,
//! `openapp_geo::Locale`) did not exist yet. p5i18n-05 lands that surface, so per the
//! in-file retarget recipe THIS file is now wired onto the real
//! `from_roots → install_translator → tr` path: it writes two on-disk `.ftl` roots to a
//! `tempfile` tempdir, builds `FluentTranslator::from_roots(&[Locale::EN_US], &[app, krate])`,
//! installs it, and reads the two keys back through the FREE FN `tr`. The local oracle is
//! DELETED (the recipe names it); the OBSERVABLE is now the resolved `Cow<'static, str>`
//! CONTENT out of the production lookup path — band-aid-immune (AP#15).
//!
//! ── The contract this seam pins (the executable acceptance contract for C2) ───────────
//!
//! I18N.md:109 — "app bundles, then per-crate bundles … conflicts resolve to the
//! highest-priority bundle … a DatePicker from a third-party crate can supply its own
//! translations for \"Today\"". The ordered roots `from_roots` receives are app FIRST
//! (index 0 = highest priority), crate SECOND.
//!
//! ── The mutations this seam catches (AP#18 revert-replay) ─────────────────────────────
//!   1. **Priority inversion** — if `from_roots` lets a LATER (crate) root override an
//!      EARLIER (app) root on a conflict, the conflicting key resolves to the crate string
//!      ("STORE") instead of the app string ("Save") → RED.
//!   2. **Single-root / first-root-only loader** — if the constructor consumes only
//!      `roots[0]`, the crate-only `today` key is never registered and resolves to the
//!      drift-G key literal "today" instead of "Today" → RED.
//!   3. **Order-agnostic merge (last-write-wins / HashMap clobber)** — breaks the app-wins
//!      assertion → RED.
//!
//! Reverting `from_roots`'s ordered priority (to single-root or last-root-wins) re-REDs the
//! conflict / crate-only asserts; reverting the slot/free-fn (`tr`) re-REDs all of them.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the equality assertions to
//! `contains`/substring, collapse the two roots into one, reorder the roots so app is no
//! longer index 0, or drop the crate-only key from the fixture — those are exactly the
//! band-aids the seam exists to forbid. Its status is governed by
//! docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests on main are the point" / "Coverage
//! allowance").
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C2 / card p5i18n-05 — translator +
//! `FluentTranslator::from_roots` ordered multi-root path).

use std::io::Write as _;
use std::path::Path;

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};

/// The app root catalog (HIGHEST priority — index 0). Defines `save-button` (the
/// conflicting key) with its own distinct string "Save". In production this is
/// `app_i18n/en-US/app.ftl`.
const APP_FTL: &str = "save-button = Save\n";

/// A crate-shipped root catalog (LOWER priority — index 1), e.g. a third-party
/// `DatePicker` crate's `crate_i18n/en-US/dp.ftl`. It carries:
///   - `save-button` = "STORE": the SAME key as the app, a DIFFERENT string — the conflict
///     the app root must win.
///   - `today` = "Today": a CRATE-ONLY key (the I18N.md:109 DatePicker scenario) the app
///     never defines — it MUST resolve from this crate root, proving multi-root contribution.
const CRATE_FTL: &str = "save-button = STORE\ntoday = Today\n";

/// Write a real on-disk `i18n/<locale>/app.ftl` under `root` (the per-root catalog
/// directory the production `FluentTranslator::from_roots` walks, I18N.md:77). Each root
/// is its own directory tree, so the two roots are fully independent on disk.
fn write_root(root: &Path, locale_dir: &str, body: &str) {
    let dir = root.join(locale_dir);
    std::fs::create_dir_all(&dir).expect("create <root>/<locale> dir");
    let mut f = std::fs::File::create(dir.join("app.ftl")).expect("create app.ftl");
    f.write_all(body.as_bytes()).expect("write app.ftl");
    f.flush().expect("flush app.ftl");
}

/// Build + install a `FluentTranslator` over the two ORDERED roots (app first, crate
/// second) and return the tempdir guard (kept alive so the on-disk `.ftl` survives the
/// resolution calls). The roots are passed to `from_roots` in PRIORITY ORDER.
fn install_ordered_app_then_crate() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let app = root.path().join("app_i18n");
    let krate = root.path().join("crate_i18n");
    write_root(&app, "en-US", APP_FTL);
    write_root(&krate, "en-US", CRATE_FTL);

    // app FIRST (highest priority, index 0), crate SECOND (lower priority).
    let translator = FluentTranslator::from_roots(&[Locale::EN_US], &[app, krate])
        .expect("FluentTranslator::from_roots parses the two on-disk en-US roots");
    install_translator(std::rc::Rc::new(translator));
    root
}

#[test]
fn conflicting_key_resolves_to_app_root_not_crate_root() {
    // I18N.md:109 highest-priority-wins: `save-button` exists in BOTH roots with DIFFERENT
    // strings; through the ordered-multi-root resolver it MUST resolve to the APP root's
    // "Save", never the crate root's "STORE". A priority inversion (mutation #1) or an
    // order-agnostic merge (mutation #3) flips this RED.
    let _root = install_ordered_app_then_crate();
    let args = TranslationArgs::new();
    let resolved = tr("save-button", &args);
    assert_eq!(
        resolved.as_ref(),
        "Save",
        "conflicting key `save-button` must resolve to the APP root's \"Save\" \
         (highest-priority root wins per I18N.md:109), not the crate root's \"STORE\"; \
         got {:?}",
        resolved.as_ref(),
    );
    // The crate's distinct string for the SAME key must NOT win.
    assert_ne!(
        resolved.as_ref(),
        "STORE",
        "the lower-priority crate root must NOT override the app root on a conflict",
    );
}

#[test]
fn crate_only_key_resolves_from_the_crate_root() {
    // The DatePicker-"Today" scenario (I18N.md:109): `today` is defined ONLY by the
    // crate-shipped root; the app never declares it. Through the ordered-multi-root
    // resolver it MUST still resolve to the crate root's "Today". A single-root /
    // first-root-only loader (mutation #2) never registers this key — it then resolves to
    // the drift-G key literal "today".
    let _root = install_ordered_app_then_crate();
    let args = TranslationArgs::new();
    let resolved = tr("today", &args);
    assert_eq!(
        resolved.as_ref(),
        "Today",
        "crate-only key `today` must resolve from the crate-shipped root (\"Today\") — a \
         single-root loader that consumes only roots[0] would miss it and return the key \
         literal; got {:?}",
        resolved.as_ref(),
    );
    // It must NOT degrade to the drift-G key literal (which is what a single-root loader
    // returns for a key it never registered).
    assert_ne!(
        resolved.as_ref(),
        "today",
        "the crate-only key must resolve to the crate string, never the drift-G key literal",
    );
}

#[test]
fn priority_inversion_resolves_the_conflict_to_the_crate_string() {
    // Direct guard on mutation #1: build the SAME two roots but pass them INVERTED (crate
    // first). The conflicting key now wrongly resolves to the crate's "STORE" — proving the
    // app-wins assertion above is exactly what fences the priority-inversion mutation.
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let app = root.path().join("app_i18n");
    let krate = root.path().join("crate_i18n");
    write_root(&app, "en-US", APP_FTL);
    write_root(&krate, "en-US", CRATE_FTL);

    // INVERTED: crate FIRST, app SECOND.
    let inverted = FluentTranslator::from_roots(&[Locale::EN_US], &[krate, app])
        .expect("from_roots parses the inverted roots");
    install_translator(std::rc::Rc::new(inverted));
    let args = TranslationArgs::new();
    assert_eq!(
        tr("save-button", &args).as_ref(),
        "STORE",
        "a priority-INVERTED loader (crate root first) resolves the conflicting key to the \
         WRONG (crate) string — proving the app-wins assertion is what fences this mutation",
    );
}

#[test]
fn single_root_app_only_loses_the_crate_only_key() {
    // Direct guard on mutation #2: build ONLY the app root. The conflicting key still
    // resolves to "Save" (the app defines it) BUT the crate-only `today` key is LOST — it
    // degrades to the drift-G key literal "today". This is the failure the crate-only
    // assertion catches when a loader consumes only roots[0].
    let root = tempfile::tempdir().expect("create i18n tempdir");
    let app = root.path().join("app_i18n");
    write_root(&app, "en-US", APP_FTL);

    let app_only = FluentTranslator::from_roots(&[Locale::EN_US], &[app])
        .expect("from_roots parses the single app root");
    install_translator(std::rc::Rc::new(app_only));
    let args = TranslationArgs::new();
    // The app's own key still resolves.
    assert_eq!(
        tr("save-button", &args).as_ref(),
        "Save",
        "the app root's own key resolves even single-root",
    );
    // But the crate-only key is gone — drift-G key literal.
    assert_eq!(
        tr("today", &args).as_ref(),
        "today",
        "a single-root (app-only) loader MUST drop the crate-only `today` key — it degrades \
         to the drift-G key literal, the failure the crate-only assertion catches",
    );
}
