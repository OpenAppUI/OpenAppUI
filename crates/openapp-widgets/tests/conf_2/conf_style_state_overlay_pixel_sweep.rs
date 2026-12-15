//! ===========================================================================
//! **Style-consistency sniffer #2 — the STATE / OVERLAY PIXEL SWEEP.**
//! ===========================================================================
//!
//! The token matrix sweep (mock lane) audits what a widget hands the painter
//! AT REST. This lane audits what the mock cannot see, on the real pipeline
//! (`WidgetApp` → `HeadlessHarness` → framebuffer), under two fully re-branded
//! themes (`brand_a` / `brand_b` — every color role differs):
//!
//! * **pseudo-states** — hover (pointer move), active (held press), focus
//!   (Tab), disabled (the builder). For each, the pixels the STATE changed
//!   (state frame vs the same brand's rest frame) must not be byte-identical
//!   under both brands: a hover wash, a focus ring or a disabled scrim that is
//!   the same color whatever the brand is a constant nobody can theme.
//! * **open overlays** — dropdown / combobox lists, menu panels, picker
//!   panels, context menus, the tooltip, the find bar, a toast. The pixels the
//!   overlay added must not be byte-identical under both brands.
//! * **accessibility preferences** — held to what `accessibility_adapt.rs`
//!   documents: `reduce_transparency` only makes role colors opaque, so the
//!   brand must survive it; `increase_contrast` snaps surface / text roles to
//!   poles BY DESIGN but only STRENGTHENS the accent, so a widget that follows
//!   `primary` must still follow it.
//! * **text ink the mock cannot see** — rich / code editors shape paragraphs
//!   without a cache key; moving ONLY `on_background` must move their pixels.
//!
//! Every mount puts the widget in a definite frame painted with ONE fixed
//! backdrop under both brands, so a transparent widget is not "brand-aware"
//! merely because the window clear shows through it.
//!
//! # Verdicts
//!
//! One failure line per `(widget, state)` / `(widget, overlay)` / widget,
//! naming how many pixels the state or overlay changed, that ALL of them are
//! identical under both brands, and the dominant constant colors. A state with
//! no visual at all is printed — whether a widget SHOULD have a hover visual
//! is a design choice, not a documented contract. An overlay the fixture
//! cannot OPEN is a failure: an arm that audits nothing is a false green.
//!
//! # How each overlay opens (learned the hard way)
//!
//! * lists / menus / pickers — a primary click on the trigger's center;
//!   `FontPicker` from its published ComboBox AX node; `SplitButton` on its
//!   inner disclosure `MenuButton` child (found by hit-chain scan);
//! * context menus — a secondary click;
//! * **tooltip** — `.tooltip(..)` renders NOTHING unless the app installs a
//!   `TooltipOverlay` (`with_overlay`), and the dwell runs on the injectable
//!   platform clock: `advance`, never bare ticks or a wall-clock sleep;
//! * **toast** — `toast(..)` is a silent no-op without an installed
//!   `ToastQueue`; push onto the queue the app was built `with_overlay`;
//! * **find bar** — surfaced by the window's `FindBarController::show()` +
//!   a focus event, with the findable registry factory installed.
//!
//! # Status
//!
//! RED on the branch until the named state / overlay ink derives from a role.
//! No allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use openapp_geo::{Point, Rect};
use openapp_platform::event::{Key, MouseButton};
use openapp_style::{AccessibilityBackend, AccessibilityPreferences, Theme};

use crate::common::on_main;
use crate::style_support::overlay::{
    center, locate, mount, mount_with, overlay_cases, region, OverlayCase, Shot, HALO, PARK,
};
use crate::style_support::roster::{brand_a, brand_b, roster, with_role_moved, Case, FRAME, INSET};

fn chain_names(theme: &Theme, case: &Case) -> Vec<String> {
    let h = mount(theme, case.build);
    h.hit_chain(Point::new(
        INSET + FRAME.width / 2.0,
        INSET + FRAME.height / 2.0,
    ))
    .iter()
    .map(|e| e.type_name.to_string())
    .collect()
}

/// The verdict for one "what did this state / overlay add" comparison.
#[derive(Debug, Default, Clone)]
struct Delta {
    /// Pixels the state changed under brand A.
    changed: usize,
    /// Of those, pixels byte-identical under brand B.
    identical: usize,
    /// The dominant constant colors among them (hex → pixel count).
    constants: Vec<(String, usize)>,
}

impl Delta {
    fn brand_invariant(&self) -> bool {
        self.changed > 0 && self.identical == self.changed
    }
}

fn delta(rest_a: &Shot, state_a: &Shot, state_b: &Shot, px: &[(u32, u32)]) -> Delta {
    let mut d = Delta::default();
    let mut tally: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for &(x, y) in px {
        if state_a.px(x, y) != rest_a.px(x, y) {
            d.changed += 1;
            if state_a.px(x, y) == state_b.px(x, y) {
                d.identical += 1;
                *tally.entry(state_a.px(x, y)).or_insert(0) += 1;
            }
        }
    }
    let mut top: Vec<([u8; 3], usize)> = tally.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    d.constants = top
        .into_iter()
        .take(3)
        .map(|(c, n)| (format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]), n))
        .collect();
    d
}

fn constants_str(d: &Delta) -> String {
    d.constants
        .iter()
        .map(|(c, n)| format!("{c}×{n}px"))
        .collect::<Vec<_>>()
        .join(", ")
}

// ─────────────────────────────────────────────────────────────────────────────
// PSEUDO-STATES
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Hover,
    Active,
    Focus,
    Disabled,
}

impl State {
    fn how(self) -> &'static str {
        match self {
            State::Hover => "the pointer moved onto its center",
            State::Active => "the primary button was held down on its center",
            State::Focus => "Tab moved keyboard focus from a fresh mount",
            State::Disabled => "it was built with `.disabled(true)`",
        }
    }
}

struct StateShots {
    bounds: Rect,
    rest: Shot,
    states: BTreeMap<State, Shot>,
}

fn state_shots(theme: &Theme, case: &Case) -> Option<StateShots> {
    let mut h = mount(theme, case.build);
    let bounds = locate(&h, case.type_name)?;
    let c = center(bounds);
    {
        let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(PARK).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let rest = Shot::take(&mut h);
    let mut states = BTreeMap::new();

    {
        let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(c).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    states.insert(State::Hover, Shot::take(&mut h));
    // A press on a widget whose CONTENT is a fixture color (ColorPicker) edits
    // that content — the delta would be caller data, not state chrome.
    if case.content.is_empty() {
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
        states.insert(State::Active, Shot::take(&mut h));
    }
    drop(h);

    // No pointer event at all on this mount: a pointer move would put the
    // runtime in pointer modality and suppress the keyboard focus ring.
    let mut h = mount(theme, case.build);
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    states.insert(State::Focus, Shot::take(&mut h));
    drop(h);

    if let Some(build_disabled) = case.build_disabled {
        let mut h = mount(theme, build_disabled);
        {
            let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(PARK).build());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        states.insert(State::Disabled, Shot::take(&mut h));
    }
    Some(StateShots {
        bounds,
        rest,
        states,
    })
}

#[test]
fn no_pseudo_state_paints_brand_invariant_ink() {
    let (offenders, notes) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        let mut notes = Vec::new();
        for case in roster() {
            let (Some(a), Some(b)) = (
                state_shots(&brand_a(), &case),
                state_shots(&brand_b(), &case),
            ) else {
                notes.push(format!(
                    "{}: not hit-testable in the frame (no states driven)",
                    case.name
                ));
                continue;
            };
            let px = region(&a.rest, Some(a.bounds), None, HALO);
            for (state, shot_a) in &a.states {
                let d = delta(&a.rest, shot_a, &b.states[state], &px);
                if d.changed == 0 {
                    notes.push(format!("{}: {state:?} has no visual", case.name));
                } else if d.brand_invariant() {
                    offenders.push(format!(
                        "{}: {state:?} — after {}, {} pixel(s) changed and ALL of them are \
                         byte-identical under two fully re-branded themes (dominant: {}) — \
                         the state's ink reads no theme role",
                        case.name,
                        state.how(),
                        d.changed,
                        constants_str(&d)
                    ));
                }
            }
        }
        (offenders, notes)
    });
    eprintln!("\n── pseudo-state notes ──\n  {}\n", notes.join("\n  "));
    assert!(
        offenders.is_empty(),
        "{} pseudo-state visual(s) are brand-invariant (WIDGETS.md \"Convention — \
         Styling\": the stock look — every state of it — is a function of the \
         Theme tokens):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

fn require_declared_presenter(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    case: &OverlayCase,
) {
    let Some(presenter_type) = case.presenter_type else {
        return;
    };
    let expected = crate::style_support::overlay::short(presenter_type());
    let rt = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .expect("presenter fixture must own MAIN");
    let mounted = {
        let arena = rt.arena();
        rt.bounds_snapshot_for_test()
            .into_iter()
            .any(|(id, bounds)| {
                bounds.size.width > 0.0
                    && bounds.size.height > 0.0
                    && arena.get(id).is_some_and(|widget| {
                        crate::style_support::overlay::short(widget.type_name()) == expected
                    })
            })
    };
    assert!(
        mounted,
        "{}: declared ordinary presenter {expected} is absent from the mounted tree",
        case.name
    );
    let label = case
        .announcement
        .expect("an ordinary presenter case must declare its announcement");
    assert!(
        rt.publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(label)),
        "{}: the declared presenter's live announcement {label:?} is absent",
        case.name
    );
}

fn overlay_shots(theme: &Theme, case: &OverlayCase) -> Option<(Rect, Shot, Shot)> {
    let mut h = mount_with(theme, case.build, case.customize);
    let bounds = locate(&h, case.type_name);
    if case.presenter_type.is_some() {
        assert!(
            bounds.is_some(),
            "{}: a declared presenter's trigger did not mount",
            case.name
        );
    }
    let bounds = bounds?;
    {
        let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(PARK).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let rest = Shot::take(&mut h);
    (case.open)(&mut h, bounds);
    require_declared_presenter(&mut h, case);
    let open = Shot::take(&mut h);
    Some((bounds, rest, open))
}

#[test]
fn no_open_overlay_paints_brand_invariant_ink() {
    let (offenders, notes) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        let mut notes = Vec::new();
        for case in overlay_cases() {
            let (Some((bounds, rest_a, open_a)), Some((_, _, open_b))) = (
                overlay_shots(&brand_a(), &case),
                overlay_shots(&brand_b(), &case),
            ) else {
                notes.push(format!("{}: trigger not hit-testable", case.name));
                continue;
            };
            // The overlay is what changed OUTSIDE the trigger's own bounds.
            let px = region(&rest_a, None, Some(bounds), HALO);
            let d = delta(&rest_a, &open_a, &open_b, &px);
            if d.changed < 200 {
                offenders.push(format!(
                    "{}: the open gesture changed only {} pixel(s) outside the trigger — \
                     the overlay did NOT open, so nothing was audited (a fixture that \
                     cannot open its overlay is a false green; fix the opener)",
                    case.name, d.changed
                ));
            } else if d.brand_invariant() {
                offenders.push(format!(
                    "{}: the open overlay painted {} pixel(s) and ALL of them are \
                     byte-identical under two fully re-branded themes (dominant: {}) — \
                     panel, rows, text and border read no theme role",
                    case.name,
                    d.changed,
                    constants_str(&d)
                ));
            } else {
                notes.push(format!(
                    "{}: overlay {} px, {} px ({:.0}%) identical under both brands (dominant constants: {})",
                    case.name,
                    d.changed,
                    d.identical,
                    100.0 * d.identical as f32 / d.changed as f32,
                    constants_str(&d)
                ));
            }
        }
        (offenders, notes)
    });
    eprintln!("\n── overlay notes ──\n  {}\n", notes.join("\n  "));
    assert!(
        offenders.is_empty(),
        "{} open-overlay problem(s) — brand-invariant ink, or an overlay the \
         fixture failed to open:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Typed roster metadata earns no credit without the actual ordinary mount.
/// These sabotage only installation/declaration, leaving real hover and dwell.
#[test]
fn control_presenter_declarations_require_the_real_mounted_type() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let tooltip_case = || {
            overlay_cases()
                .into_iter()
                .find(|case| {
                    case.presenter_type.is_some_and(|name| {
                        name() == std::any::type_name::<openapp_widgets::TooltipOverlay>()
                    })
                })
                .expect("the shared roster must contain the real Tooltip presenter case")
        };
        let mut absent = tooltip_case();
        absent.customize = |app| app;
        let mut mismatched = tooltip_case();
        mismatched.presenter_type = Some(std::any::type_name::<openapp_widgets::ToastQueue>);
        for case in [absent, mismatched] {
            let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = overlay_shots(&brand_a(), &case);
            }))
            .expect_err("a missing or mismatched presenter must not earn roster coverage");
            let message = failure
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| failure.downcast_ref::<&str>().copied())
                .unwrap_or("");
            assert!(message.contains("declared ordinary presenter")
                && message.contains("is absent from the mounted tree"),
                "the control must fail at mounted-type membership, not an unrelated panic: {message}");
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// ACCESSIBILITY PREFERENCES
// ─────────────────────────────────────────────────────────────────────────────

struct FixedPrefs(AccessibilityPreferences);

impl AccessibilityBackend for FixedPrefs {
    fn current(&self) -> AccessibilityPreferences {
        self.0
    }
    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {}
}

fn rest_shot(theme: &Theme, case: &Case) -> Option<(Rect, Shot)> {
    let mut h = mount(theme, case.build);
    let bounds = locate(&h, case.type_name)?;
    {
        let _ = h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(PARK).build());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    Some((bounds, Shot::take(&mut h)))
}

fn differs(a: &Shot, b: &Shot, px: &[(u32, u32)]) -> usize {
    px.iter()
        .filter(|(x, y)| a.px(*x, *y) != b.px(*x, *y))
        .count()
}

fn with_prefs<R>(prefs: Option<AccessibilityPreferences>, f: impl FnOnce() -> R) -> R {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    if let Some(p) = prefs {
        openapp_style::__test_support_install_backend(Box::new(FixedPrefs(p)));
    }
    let out = f();
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    out
}

/// `reduce_transparency` is documented to make partially-transparent ROLE
/// colors opaque and nothing else (accessibility_adapt.rs "What the two flags
/// do") — so a widget that follows the brand at default prefs must still
/// follow it.
#[test]
fn reduce_transparency_keeps_the_brand() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut prefs = AccessibilityPreferences::default();
        prefs.reduce_transparency = true;
        let mut offenders = Vec::new();
        for case in roster() {
            let plain = with_prefs(None, || {
                Some((rest_shot(&brand_a(), &case)?, rest_shot(&brand_b(), &case)?))
            });
            let adapted = with_prefs(Some(prefs), || {
                Some((rest_shot(&brand_a(), &case)?, rest_shot(&brand_b(), &case)?))
            });
            let (Some(((bounds, pa), (_, pb))), Some(((_, aa), (_, ab)))) = (plain, adapted) else {
                continue;
            };
            let px = region(&pa, Some(bounds), None, HALO);
            let (before, after) = (differs(&pa, &pb, &px), differs(&aa, &ab, &px));
            if before > 0 && after == 0 {
                offenders.push(format!(
                    "{}: {before} pixel(s) follow the brand at default prefs; with \
                     reduce-transparency ON none do — opaque constants replaced the roles",
                    case.name
                ));
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} widget(s) stop following the brand under reduce-transparency:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// `increase_contrast` is documented to SNAP `background` / `surface` /
/// `on_*` to poles but to STRENGTHEN — not replace — the accent roles. So a
/// widget whose pixels move when ONLY `primary` moves at default prefs must
/// still move with `primary` under increase-contrast.
#[test]
fn increase_contrast_keeps_the_accent() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut prefs = AccessibilityPreferences::default();
        prefs.increase_contrast = true;
        let base = brand_a();
        let moved = with_role_moved(&base, 0); // primary only
        let mut offenders = Vec::new();
        for case in roster() {
            let plain = with_prefs(None, || {
                Some((rest_shot(&base, &case)?, rest_shot(&moved, &case)?))
            });
            let adapted = with_prefs(Some(prefs), || {
                Some((rest_shot(&base, &case)?, rest_shot(&moved, &case)?))
            });
            let (Some(((bounds, pa), (_, pb))), Some(((_, aa), (_, ab)))) = (plain, adapted) else {
                continue;
            };
            let px = region(&pa, Some(bounds), None, HALO);
            let (before, after) = (differs(&pa, &pb, &px), differs(&aa, &ab, &px));
            if before > 0 && after == 0 {
                offenders.push(format!(
                    "{}: {before} pixel(s) follow `primary` at default prefs; with \
                     increase-contrast ON none do — the accent was replaced, not strengthened",
                    case.name
                ));
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} widget(s) lose the accent under increase-contrast:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// TEXT INK THE MOCK CANNOT SEE
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn editor_text_ink_follows_on_background() {
    let offenders = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        let editors = [
            "TextField",
            "TextArea",
            "RichTextField",
            "RichTextArea",
            "CodeArea",
        ];
        for case in roster().into_iter().filter(|c| editors.contains(&c.name)) {
            let base = brand_a();
            let moved = with_role_moved(&base, 5); // on_background only
            let (Some((bounds, a)), Some((_, b))) =
                (rest_shot(&base, &case), rest_shot(&moved, &case))
            else {
                offenders.push(format!(
                    "{}: not hit-testable in the frame; chain at center = {:?}",
                    case.name,
                    chain_names(&base, &case)
                ));
                continue;
            };
            let px = region(&a, Some(bounds), None, 0.0);
            if differs(&a, &b, &px) == 0 {
                offenders.push(format!(
                    "{}: moving ONLY `on_background` changed no pixel inside its bounds — \
                     its text is not inked from the cascaded `color`",
                    case.name
                ));
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} editor(s) ink their text from something other than `on_background`:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DISCRIMINATOR CONTROLS
// ─────────────────────────────────────────────────────────────────────────────

/// The delta verdict discriminates: a Button's hover visual follows the brand
/// (its fill is `primary`), and the fixed frame backdrop really is identical
/// under both brands (so a transparent widget cannot pass by showing the
/// window clear).
#[test]
fn control_backdrop_is_constant_and_button_hover_follows_the_brand() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let case = roster().into_iter().find(|c| c.name == "Button").unwrap();
        let a = state_shots(&brand_a(), &case).expect("Button is hit-testable");
        let b = state_shots(&brand_b(), &case).expect("Button is hit-testable");
        // A backdrop pixel far from the widget, inside the frame.
        let (bx, by) = (
            (INSET + FRAME.width - 8.0) as u32,
            (INSET + FRAME.height - 8.0) as u32,
        );
        assert_eq!(
            a.rest.px(bx, by),
            [0x7E, 0x7E, 0x7E],
            "the frame paints the fixed backdrop"
        );
        assert_eq!(
            a.rest.px(bx, by),
            b.rest.px(bx, by),
            "…identically under both brands"
        );
        let px = region(&a.rest, Some(a.bounds), None, HALO);
        assert!(
            differs(&a.rest, &b.rest, &px) > 0,
            "Button at rest must differ between the brands (its fill is `primary`)"
        );
        let d = delta(
            &a.rest,
            &a.states[&State::Hover],
            &b.states[&State::Hover],
            &px,
        );
        assert!(d.changed > 0, "Button must have a hover visual");
        assert!(
            !d.brand_invariant(),
            "Button's hover ink follows the brand: {d:?}"
        );
        // And the verdict fires on a synthetic constant: compare a state frame
        // with ITSELF as "the other brand".
        let fake = delta(
            &a.rest,
            &a.states[&State::Hover],
            &a.states[&State::Hover],
            &px,
        );
        assert!(
            fake.brand_invariant(),
            "identical frames must read as invariant"
        );
    });
}
