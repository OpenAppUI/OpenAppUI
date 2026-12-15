//! Behavioral witnesses — `Theme::adapted_for_accessibility`, the
//! rendering consumer for `increase_contrast` / `reduce_transparency`
//! (deferral-audit closure: both flags were plumbed into
//! `AccessibilityPreferences` but had ZERO Theme/paint consumers).
//!
//! RED at pre-fix HEAD: the method did not exist (source-presence
//! AP#15 idiom); the runtime-observable half is additionally pinned by
//! the openapp-widget ingestion-edge seam
//! (`seam_a11y_theme_recolors_window`), which fails BEHAVIORALLY at
//! HEAD (a contrast flip changed no painted output).

use openapp_paint::{Color, Paint};

use openapp_style::{defaults, AccessibilityPreferences, ButtonVariantKind, Theme};

fn prefs(increase_contrast: bool, reduce_transparency: bool) -> AccessibilityPreferences {
    let mut p = AccessibilityPreferences::default();
    p.increase_contrast = increase_contrast;
    p.reduce_transparency = reduce_transparency;
    p
}

/// Both flags off ⇒ the adapted theme is byte-identical to the input,
/// for BOTH built-in modes. Anything else would mean every app
/// re-cascades on a no-op preference set.
#[test]
fn identity_when_both_flags_off() {
    let p = prefs(false, false);
    assert_eq!(Theme::light().adapted_for_accessibility(&p), Theme::light());
    assert_eq!(Theme::dark().adapted_for_accessibility(&p), Theme::dark());
}

/// High contrast pushes the default-text-on-window ratio to WCAG AAA
/// (>= 7.0) in both modes, strictly above the stock baseline, without
/// flipping the authoritative mode bit.
#[test]
fn increase_contrast_reaches_aaa_default_text_in_both_modes() {
    let p = prefs(true, false);
    for (label, base) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let baseline = (base.on_background).contrast_against(base.background);
        let hc = base.adapted_for_accessibility(&p);
        let got = (hc.on_background).contrast_against(hc.background);
        assert!(
            got >= 7.0,
            "{label}: high-contrast default text must reach WCAG AAA \
             (>= 7.0); got {got:.2}"
        );
        assert!(
            got >= baseline,
            "{label}: high contrast must never LOWER the stock ratio \
             ({baseline:.2} -> {got:.2})"
        );
        assert_eq!(
            hc.is_dark(),
            base.is_dark(),
            "{label}: the authoritative mode bit must survive adaptation"
        );
        // The surface (panel/card/input backdrop) reads at the same bar.
        assert!(
            (hc.on_background).contrast_against(hc.surface) >= 7.0,
            "{label}: on_background vs surface must also reach >= 7.0"
        );
    }
}

/// High contrast strengthens the accent roles until the on-accent
/// label reads at AAA — the stock light `#007AFF` primary sits at
/// ~3.2:1 against its white label, so this arm is a REAL change, not a
/// pass-through.
#[test]
fn increase_contrast_strengthens_accents_for_their_label() {
    let p = prefs(true, false);
    for (label, base) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let hc = base.adapted_for_accessibility(&p);
        let primary_ratio = (hc.on_primary).contrast_against(hc.primary);
        // theme-roles: `error` is strengthened against its OWN ink.
        let error_ratio = (hc.on_error).contrast_against(hc.error);
        assert!(
            primary_ratio >= 7.0,
            "{label}: on_primary vs strengthened primary must reach \
             >= 7.0; got {primary_ratio:.2}"
        );
        assert!(
            error_ratio >= 7.0,
            "{label}: on_error vs strengthened error must reach \
             >= 7.0; got {error_ratio:.2}"
        );
    }
    // Baseline proof that the light-mode arm genuinely moved: stock
    // light primary vs its label is BELOW the bar.
    let stock = Theme::light();
    assert!(
        (stock.on_primary).contrast_against(stock.primary) < 7.0,
        "precondition drifted: stock light primary already >= 7.0 — \
         re-derive this witness against a below-bar accent"
    );
}

/// CARD B1 invariant: the button packs are a PURE FUNCTION of the adapted roles
/// — the accent packs' base fill follows the adapted `primary` / `error` roles
/// (resolved on read by `defaults::button_slots`; there is no stored second
/// palette source at all).
#[test]
fn increase_contrast_rederives_buttons_from_adapted_roles() {
    let p = prefs(true, false);
    let solid = |t: &Theme, k: ButtonVariantKind| -> Option<Color> {
        match defaults::button_slots(t, k)
            .base
            .and_then(|s| s.background)
            .map(|b| b.resolve(t))
        {
            Some(Paint::Solid(c)) => Some(c),
            _ => None,
        }
    };
    for base in [Theme::light(), Theme::dark()] {
        let hc = base.adapted_for_accessibility(&p);
        assert_eq!(
            solid(&hc, ButtonVariantKind::Primary),
            Some(hc.primary),
            "the Primary pack fill must follow the adapted primary role"
        );
        assert_eq!(
            solid(&hc, ButtonVariantKind::Destructive),
            Some(hc.error),
            "the Destructive pack fill must follow the adapted error role"
        );
    }
}

/// Reduce-transparency: partially-transparent RESTING token surfaces become
/// fully opaque; `alpha == 0` ("no fill at all") is deliberately untouched.
///
/// CARD B1: a `Theme` is TOKENS ONLY. Reduce Transparency opacifies the
/// translucent token ROLES, and every RESTING widget surface derives from those
/// roles (or from an already-opaque baked constant), so opacifying the roles is
/// what reaches the packs — proven here by (a) the surface / background roles
/// going opaque, and (b) the text-field default pack (which reads `surface`)
/// coming back opaque. The former custom-sub-theme opacify legs
/// (dialog / text-field gradient / menu-separator / toolbar / hover) tested
/// stored sub-theme fields that no longer exist and are removed; the pseudo-state
/// affordance exclusion is now structural (state washes are a separate slot the
/// transform never touches).
#[test]
fn reduce_transparency_opacifies_resting_surfaces_only() {
    let p = prefs(false, true);

    // A theme with genuinely translucent token surfaces.
    let mut t = Theme::light();
    t.surface = Color::rgba(0xFF, 0xFF, 0xFF, 0x80);
    t.background = Color::rgba(0xF5, 0xF5, 0xF7, 0xC0);

    let rt = t.adapted_for_accessibility(&p);

    assert_eq!(
        rt.surface.a(),
        0xFF,
        "translucent surface role must opacify"
    );
    assert_eq!(
        rt.background.a(),
        0xFF,
        "translucent background role must opacify"
    );
    // The text-field default pack reads the (now-opaque) surface role, so the
    // reduce-transparency adaptation reaches the field surface by construction.
    match defaults::text_field_slots(&rt)
        .base
        .and_then(|s| s.background)
        .map(|b| b.resolve(&rt))
    {
        Some(Paint::Solid(c)) => assert_eq!(
            c.a(),
            0xFF,
            "the text-field default surface (= the surface role) must be opaque \
             under Reduce Transparency"
        ),
        other => panic!("text-field pack background variant changed: {other:?}"),
    }

    // `alpha == 0` roles are "no fill at all" and must NOT be opacified (that
    // would paint a slab). The toolbar base fill is `TOOLBAR_FILL_TRANSPARENT`
    // (alpha 0) — resolved from a baked constant, never touched by the role
    // opacify — so its pack stays alpha-0.
    match defaults::button_slots(&rt, ButtonVariantKind::Toolbar)
        .base
        .and_then(|s| s.background)
        .map(|b| b.resolve(&rt))
    {
        Some(Paint::Solid(c)) => assert_eq!(
            c.a(),
            0x00,
            "the toolbar transparent base is 'no fill at all' — stays alpha 0"
        ),
        other => panic!("toolbar pack background variant changed: {other:?}"),
    }

    // Idempotence: re-adapting an already-adapted theme is the identity.
    let once = t.adapted_for_accessibility(&p);
    assert_eq!(
        once.adapted_for_accessibility(&p),
        once,
        "reduce_transparency is idempotent — re-adapting an already-adapted \
         theme must be the identity"
    );
    let light_once = Theme::light().adapted_for_accessibility(&p);
    assert_eq!(
        light_once.adapted_for_accessibility(&p),
        light_once,
        "idempotent on the built-in light theme too"
    );
}

/// Totality on hostile roles: accent == label == mid-gray must still
/// terminate and deliver a readable (>= 7.0) on-accent ratio — the
/// defensive contract behind marketing accessibility as WORKING.
#[test]
fn adaptation_is_total_on_hostile_roles() {
    let p = prefs(true, true);
    let mut t = Theme::light();
    let mid = Color::rgb(0x80, 0x80, 0x80);
    t.primary = mid;
    t.error = mid;
    t.on_primary = mid;
    t.on_background = mid;
    t.background = Color::rgba(0x80, 0x80, 0x80, 0x33);
    t.surface = Color::rgba(0x80, 0x80, 0x80, 0x00);

    let hc = t.adapted_for_accessibility(&p);
    assert!(
        (hc.on_primary).contrast_against(hc.primary) >= 7.0,
        "hostile all-mid-gray roles must still strengthen to >= 7.0"
    );
    assert!(
        (hc.on_background).contrast_against(hc.background) >= 7.0,
        "hostile default-text roles must still reach >= 7.0"
    );
    // Both flags together: surfaces are poles (opaque by construction).
    assert_eq!(hc.background.a(), 0xFF);
}

/// Order-of-application coherence: contrast + transparency together
/// equal contrast-then-transparency (the documented composition), and
/// applying the transform twice is a no-op (idempotence — the
/// ingestion edge may re-run it on already-adapted values without
/// drift).
#[test]
fn adaptation_is_idempotent() {
    let p = prefs(true, true);
    for base in [Theme::light(), Theme::dark()] {
        let once = base.adapted_for_accessibility(&p);
        let twice = once.adapted_for_accessibility(&p);
        assert_eq!(once, twice, "adapting an adapted theme must be a no-op");
    }
}

// Non-pole colors make any accidental generic black/white override observable.
const CHOSEN_HC_COLORS: [[u8; 3]; 6] = [
    [21, 35, 49],
    [231, 219, 207],
    [65, 77, 89],
    [199, 187, 175],
    [43, 109, 157],
    [241, 229, 217],
];

fn chosen_hc_prefs() -> AccessibilityPreferences {
    let mut p = prefs(true, false);
    p.chosen_system_colors = Some(CHOSEN_HC_COLORS);
    p
}

#[test]
fn chosen_high_contrast_palette_preserves_all_window_button_and_highlight_roles() {
    let p = chosen_hc_prefs();
    for base in [Theme::light(), Theme::dark()] {
        let t = base.adapted_for_accessibility(&p);
        assert_eq!([t.background, t.surface], [Color::rgb(21, 35, 49); 2]);
        assert_eq!(
            [t.on_background, t.on_background_muted],
            [Color::rgb(231, 219, 207); 2]
        );
        assert_eq!(t.secondary, Color::rgb(65, 77, 89));
        assert_eq!(t.on_secondary, Color::rgb(199, 187, 175));
        assert_eq!(
            [
                t.primary,
                t.error,
                t.success,
                t.warning,
                t.info,
                t.selection
            ],
            [Color::rgb(43, 109, 157); 6]
        );
        assert_eq!(
            [
                t.on_primary,
                t.on_error,
                t.on_success,
                t.on_warning,
                t.on_info,
                t.on_selection
            ],
            [Color::rgb(241, 229, 217); 6]
        );
        assert_eq!(t.is_dark(), base.is_dark());
        assert!(t.focus_ring.width >= 3.0);
        assert_eq!(t.adapted_for_accessibility(&p), t);
        let primary = defaults::button_slots(&t, ButtonVariantKind::Primary)
            .base
            .unwrap();
        let secondary = defaults::button_slots(&t, ButtonVariantKind::Secondary)
            .base
            .unwrap();
        let Paint::Solid(primary_fill) = primary.background.unwrap().resolve(&t) else {
            panic!("chosen high contrast primary background must be solid");
        };
        assert_eq!(primary_fill, Color::rgb(43, 109, 157));
        assert_eq!(
            primary.color.unwrap().resolve(&t),
            Color::rgb(241, 229, 217)
        );
        let Paint::Solid(secondary_fill) = secondary.background.unwrap().resolve(&t) else {
            panic!("chosen high contrast secondary background must be solid");
        };
        assert_eq!(secondary_fill, Color::rgb(65, 77, 89));
        assert_eq!(
            secondary.color.unwrap().resolve(&t),
            Color::rgb(199, 187, 175)
        );
    }
}

#[test]
fn chosen_palette_is_ignored_when_high_contrast_is_off_and_survives_other_flags() {
    let mut p = chosen_hc_prefs();
    p.increase_contrast = false;
    assert_eq!(Theme::light().adapted_for_accessibility(&p), Theme::light());
    assert_eq!(Theme::dark().adapted_for_accessibility(&p), Theme::dark());
    p.increase_contrast = true;
    let chosen = Theme::light().adapted_for_accessibility(&p);
    p.reduce_motion = true;
    p.reduce_transparency = true;
    let combined = Theme::light().adapted_for_accessibility(&p);
    assert_eq!(combined.background, chosen.background);
    assert_eq!(combined.on_background, chosen.on_background);
    assert_eq!(combined.secondary, chosen.secondary);
    assert_eq!(combined.on_secondary, chosen.on_secondary);
    assert_eq!(combined.selection, chosen.selection);
    assert_eq!(combined.on_selection, chosen.on_selection);
    assert_eq!(combined.motion, openapp_style::MotionScale::instant());
    assert_eq!(combined.adapted_for_accessibility(&p), combined);
}

#[test]
fn accessibility_memo_equality_includes_palette_only_changes() {
    use openapp_geo::MemoEq;
    let first = chosen_hc_prefs();
    let mut second = first;
    second.chosen_system_colors.as_mut().unwrap()[0] = [67, 79, 91];
    assert!(first.memo_eq(&first));
    assert!(!first.memo_eq(&second));
}
