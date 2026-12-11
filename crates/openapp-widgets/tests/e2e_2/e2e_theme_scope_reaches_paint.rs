//! ===========================================================================
//! **`with_theme` scope — the scoped brand reaches the PIXELS, per widget.**
//! ===========================================================================
//!
//! `docs/WIDGETS.md` §66 / "Theme all, style one": a `with_theme(spec, child)`
//! scope re-roots BOTH theme channels for its subtree — the structural cascade
//! (`ctx.theme`) and the resolved app theme (`ctx.app_theme()`) — so "every
//! widget's default pack re-resolves from these tokens". A widget that reads
//! its default from a third source (a build-time snapshot, a window-level
//! signal, a private constant) keeps the WINDOW brand inside the scope.
//!
//! The probe mounts the SAME widget twice in one window: once at the window
//! theme (brand A — every role a sentinel) and once inside
//! `with_theme(ThemeSpec::from_roles(brand B))`, stacked vertically. Every
//! framebuffer pixel that exactly matches ANY brand-A role is outer ink; any
//! brand-B role, inner ink. Three facts are pinned per widget:
//!
//! 1. the outer instance emits brand-A ink (the widget consumes roles at all),
//! 2. the inner instance emits brand-B ink (the scope reached its paint),
//! 3. no brand-A ink lies at or below the first brand-B row — the inner
//!    instance leaked nothing from the window brand.
//!
//! A widget where the scope does not reach the paint, or where the scoped
//! instance still shows the window brand, is a failure line. Widgets that
//! consume no role in their resting paint fail by name: their fixture has not
//! observed the scoped-theme contract.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, modal_dialog, spacer_of, with_theme};

use crate::common::on_main;

// ─────────────────────────────────────────────────────────────────────────────
// BRANDS — two light themes, every role a pairwise-distinct sentinel.
// ─────────────────────────────────────────────────────────────────────────────

fn brand_a() -> Theme {
    crate::style_support::roster::brand_a()
}
fn brand_b() -> Theme {
    crate::style_support::roster::brand_b()
}

fn role_keys(t: &Theme) -> BTreeSet<[u8; 3]> {
    let mut keys: BTreeSet<_> = crate::style_support::roster::ROLE_NAMES
        .into_iter()
        .zip(crate::style_support::roster::roles(t))
        // Window clear is not evidence of a widget consuming a theme role.
        .filter(|(name, _)| *name != "background")
        .map(|(_, color)| [color.r(), color.g(), color.b()])
        .collect();
    let indicator = openapp_style::defaults::indicator(t);
    keys.insert([indicator.r(), indicator.g(), indicator.b()]);
    keys
}

const WIN: openapp_geo::Size = openapp_geo::Size {
    width: 360.0,
    height: 420.0,
};

use crate::style_support::census::ThemeCase as Case;
use crate::style_support::census::ThemeObservation;
#[cfg(feature = "__test-support")]
#[path = "theme_reference.rs"]
mod theme_reference;

fn roster() -> Vec<Case> {
    crate::style_support::census::theme()
}

// ─────────────────────────────────────────────────────────────────────────────
// THE PROBE
// ─────────────────────────────────────────────────────────────────────────────

/// Two instances of the widget: outer at the window brand A, inner wrapped in
/// a `with_theme` scope carrying brand B, stacked with a spacer between.
fn mount(case: &Case) -> HeadlessHarness<WidgetApp> {
    let build = case.build;
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(12.0))
                .child(build())
                .child(spacer_of(24.0))
                .child(with_theme(ThemeSpec::from_roles(brand_b(), false), build())),
        )
    })
    .theme(Signal::new(brand_a()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

#[derive(Debug, Default)]
struct Finding {
    reference: Option<(usize, usize)>,
    paired: Option<PairedBodyEvidence>,
    static_evidence: Option<crate::style_support::new_fixture_support::StaticEvidence>,
    fixture_failure: Option<String>,
    a_pixels: usize,
    b_pixels: usize,
    /// Lowest (max y) brand-A row and highest (min y) brand-B row.
    a_max_y: Option<u32>,
    b_min_y: Option<u32>,
}

impl Finding {
    fn no_role_ink(&self) -> bool {
        self.static_evidence.is_none() && self.reference.is_none() && self.a_pixels == 0
    }
    fn scope_blind(&self) -> bool {
        self.a_pixels > 0 && self.b_pixels == 0
    }
    fn leaks_window_brand(&self) -> bool {
        self.paired
            .as_ref()
            .is_some_and(|e| e.window_ink_inside_scoped_body > 0)
            || matches!((self.a_max_y, self.b_min_y), (Some(a), Some(b)) if a >= b)
    }
}

/// A popup has its own mounted placement, so compare separate real opens.
/// Both receive the same window brand; only the second source subtree is scoped.
#[derive(Debug)]
struct PairedBodyEvidence {
    unscoped_body: openapp_geo::Rect,
    scoped_body: openapp_geo::Rect,
    window_ink_inside_scoped_body: usize,
}

fn opened_body(
    case: &Case,
    scoped: bool,
) -> Result<(HeadlessHarness<WidgetApp>, openapp_geo::Rect), String> {
    use crate::style_support::new_fixture_support::{self, Contract};
    let observed = match case.fixture_contract {
        Contract::PopupBody { observed, .. } | Contract::Presented { observed } => observed,
        Contract::FindBar => "FindBar",
        Contract::DetachedTooltip => "TooltipOverlay",
        _ => return Err(format!("{}: no opened-body contract", case.name)),
    };
    let build = case.build;
    let app = WidgetApp::new(move || {
        if scoped {
            WidgetApp::root(
                column().child(with_theme(ThemeSpec::from_roles(brand_b(), false), build())),
            )
        } else {
            WidgetApp::root(column().child(build()))
        }
    })
    .theme(Signal::new(brand_a()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rect = new_fixture_support::prepare(&mut h, case.fixture_contract, observed)?.ok_or_else(
        || {
            format!(
                "{}: opening did not produce an actual observation body",
                case.name
            )
        },
    )?;
    Ok((h, rect))
}

fn count_body_roles(
    h: &mut HeadlessHarness<WidgetApp>,
    rect: openapp_geo::Rect,
    roles: &BTreeSet<[u8; 3]>,
) -> usize {
    let (width, height) = h.physical_size();
    assert!(
        rect.size.width > 0.0 && rect.size.height > 0.0,
        "observed body is empty"
    );
    let frame = h.framebuffer_rgba();
    let mut pixels = 0;
    for y in (rect.origin.y.max(0.0).ceil() as u32)
        ..((rect.origin.y + rect.size.height).floor() as u32).min(height)
    {
        for x in (rect.origin.x.max(0.0).ceil() as u32)
            ..((rect.origin.x + rect.size.width).floor() as u32).min(width)
        {
            let offset = (y as usize * width as usize + x as usize) * 4;
            if roles.contains(&[frame[offset], frame[offset + 1], frame[offset + 2]]) {
                pixels += 1;
            }
        }
    }
    pixels
}

fn probe_opened_body(case: &Case) -> Finding {
    let mut f = Finding::default();
    let (mut plain, plain_rect) = match opened_body(case, false) {
        Ok(value) => value,
        Err(error) => {
            f.fixture_failure = Some(error);
            return f;
        }
    };
    f.a_pixels = count_body_roles(&mut plain, plain_rect, &role_keys(&brand_a()));
    let (mut scoped, scoped_rect) = match opened_body(case, true) {
        Ok(value) => value,
        Err(error) => {
            f.fixture_failure = Some(error);
            return f;
        }
    };
    f.b_pixels = count_body_roles(&mut scoped, scoped_rect, &role_keys(&brand_b()));
    f.paired = Some(PairedBodyEvidence {
        unscoped_body: plain_rect,
        scoped_body: scoped_rect,
        window_ink_inside_scoped_body: count_body_roles(
            &mut scoped,
            scoped_rect,
            &role_keys(&brand_a()),
        ),
    });
    f
}

fn probe(case: &Case) -> Finding {
    if matches!(case.observation, ThemeObservation::ReferencePixels { .. }) {
        #[cfg(feature = "__test-support")]
        let result = theme_reference::observe(case);
        #[cfg(not(feature = "__test-support"))]
        let result: Result<(usize, usize), String> =
            Err("reference theme observation requires __test-support".into());
        return match result {
            Ok(evidence) => Finding {
                reference: Some(evidence),
                ..Finding::default()
            },
            Err(error) => Finding {
                fixture_failure: Some(error),
                ..Finding::default()
            },
        };
    }
    if matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::EmptyStructure
    ) {
        crate::style_support::new_fixture_support::observe_empty(case.build, case.type_segment);
        let Some(build) = case.nonempty_companion else {
            return Finding {
                fixture_failure: Some(
                    "empty structure lacks its meaningful populated companion".into(),
                ),
                ..Finding::default()
            };
        };
        return probe(&Case {
            observation: case.observation,
            name: case.name,
            type_segment: case.type_segment,
            nonempty_companion: None,
            fixture_contract: crate::style_support::new_fixture_support::Contract::Mounted,
            build,
        });
    }
    if matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::PopupBody { .. }
            | crate::style_support::new_fixture_support::Contract::Presented { .. }
            | crate::style_support::new_fixture_support::Contract::FindBar
            | crate::style_support::new_fixture_support::Contract::DetachedTooltip
    ) {
        return probe_opened_body(case);
    }

    if let Some(evidence) =
        crate::style_support::new_fixture_support::observe_static(case.build, case.fixture_contract)
    {
        return Finding {
            static_evidence: Some(evidence),
            ..Finding::default()
        };
    }
    let mut h = mount(case);
    let a = role_keys(&brand_a());
    let b = role_keys(&brand_b());
    let (w, hgt) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let row = w as usize * 4;
    let mut f = Finding::default();
    if !matches!(
        case.fixture_contract,
        crate::style_support::new_fixture_support::Contract::Existing
            | crate::style_support::new_fixture_support::Contract::Mounted
    ) {
        f.fixture_failure = Some(format!("{:?}: explicit themed fixture contract awaiting observation adapter; no scope observation credited", case.fixture_contract));
        return f;
    }
    for y in 0..hgt {
        for x in 0..w {
            let o = y as usize * row + x as usize * 4;
            let px = [rgba[o], rgba[o + 1], rgba[o + 2]];
            if a.contains(&px) {
                f.a_pixels += 1;
                f.a_max_y = Some(f.a_max_y.map_or(y, |m| m.max(y)));
            } else if b.contains(&px) {
                f.b_pixels += 1;
                f.b_min_y = Some(f.b_min_y.map_or(y, |m| m.min(y)));
            }
        }
    }
    f
}

fn probe_all() -> Vec<(&'static str, Finding)> {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        roster().iter().map(|c| (c.name, probe(c))).collect()
    })
}

fn print_report(all: &[(&str, Finding)]) {
    eprintln!("\n── with_theme scope reaches paint (role-exact pixels: outer=A, inner=B) ──");
    for (name, f) in all {
        if let Some((changed, compared)) = f.reference {
            eprintln!("{name:<18} reference_theme_changed={changed} exact_scope_pixels={compared}");
        }
        if let Some(evidence) = &f.paired {
            eprintln!(
                "{name:<18} plain_body={:?} scoped_body={:?} window_ink_in_scope={}",
                evidence.unscoped_body,
                evidence.scoped_body,
                evidence.window_ink_inside_scoped_body
            );
        }
        if let Some(evidence) = &f.static_evidence {
            eprintln!(
                "{name:<18} contract={:?} invariant_pixels={} observed_frames={}",
                evidence.contract, evidence.invariant_pixels, evidence.geometry_frames
            );
        }
        eprintln!(
            "{name:<18} A={:<6} B={:<6} A.max_y={:?} B.min_y={:?} {}{}{}",
            f.a_pixels,
            f.b_pixels,
            f.a_max_y,
            f.b_min_y,
            if f.no_role_ink() { "NO-ROLE-INK " } else { "" },
            if f.scope_blind() { "SCOPE-BLIND " } else { "" },
            if f.leaks_window_brand() {
                "LEAKS-WINDOW-BRAND "
            } else {
                ""
            },
        );
    }
    eprintln!();
}

// ─────────────────────────────────────────────────────────────────────────────
// THE VERDICT
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn scoped_brand_reaches_every_role_consuming_widget() {
    let all = probe_all();
    crate::style_support::census::assert_observed("theme", all.iter().map(|(name, _)| *name));
    print_report(&all);
    let mut offenders: Vec<String> = Vec::new();
    for (name, f) in &all {
        if let Some(error) = &f.fixture_failure {
            offenders.push(format!("{name}: {error}"));
        }
        if f.scope_blind() {
            offenders.push(format!(
                "{name}: the window-brand instance painted {} role-exact pixels but \
                 the `with_theme` instance painted NONE of the scope's roles — the \
                 widget resolves its default from something other than `ctx.theme` \
                 / `ctx.app_theme()`",
                f.a_pixels
            ));
        }
        if f.leaks_window_brand() {
            offenders.push(format!(
                "{name}: window-brand ink reaches down to row {:?} while the scoped \
                 instance starts at row {:?} — the scoped instance still paints the \
                 WINDOW brand",
                f.a_max_y, f.b_min_y
            ));
        }
        offenders.extend(missing_theme_fixture(name, f));
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) do not honour a `with_theme` scope (WIDGETS.md §66: a scope \
         re-roots BOTH theme channels for its subtree):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: a widget mounted WITHOUT a scope, twice, shows only
/// brand-A ink — brand B can only come from the scope.
#[test]
fn without_a_scope_only_the_window_brand_is_painted() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .child(button("OK"))
                    .child(spacer_of(24.0))
                    .child(button("OK")),
            )
        })
        .theme(Signal::new(brand_a()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let a = role_keys(&brand_a());
        let b = role_keys(&brand_b());
        let (w, hgt) = h.physical_size();
        let rgba = h.framebuffer_rgba();
        let (mut na, mut nb) = (0usize, 0usize);
        for i in 0..(w * hgt) as usize {
            let px = [rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]];
            if a.contains(&px) {
                na += 1;
            } else if b.contains(&px) {
                nb += 1;
            }
        }
        assert!(na > 0, "the window brand must paint");
        assert_eq!(nb, 0, "brand B can only come from a with_theme scope");
    });
}

/// **overlay-cascade — the scope reaches an OPEN MODAL.** A modal is
/// window-rooted for geometry and stacking only; its cascade starts at the node
/// that declared it. Declared inside `with_theme(brand B)` under a window-brand-A
/// app, the open modal (card + body text) paints brand-B roles. The modal is the
/// only thing in the scope, and the scope node itself paints nothing, so every
/// brand-B pixel is the modal's.
#[test]
fn scoped_brand_reaches_an_open_modal() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let app = WidgetApp::new(|| {
            WidgetApp::root(column().child(button("OK")).child(with_theme(
                ThemeSpec::from_roles(brand_b(), false),
                modal_dialog(Signal::new(true), openapp_widgets::text("Body")),
            )))
        })
        .theme(Signal::new(brand_a()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let b = role_keys(&brand_b());
        let (w, hgt) = h.physical_size();
        let rgba = h.framebuffer_rgba();
        let nb = (0..(w * hgt) as usize)
            .filter(|i| b.contains(&[rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]]))
            .count();
        assert!(
            nb > 0,
            "a modal declared inside `with_theme(brand B)` painted NO brand-B role \
             pixel — the open modal cascades from the WINDOW root, not from its \
             declaring node"
        );
    });
}

// Lack of measurable role ink is missing coverage, not a successful scope probe.
fn missing_theme_fixture(name: &str, finding: &Finding) -> Option<String> {
    finding.no_role_ink().then(|| format!(
        "{name}: missing meaningful theme fixture: no window-brand role ink; scope propagation was not observed"
    ))
}

#[test]
fn theme_fixture_control_names_unobserved_role_ink() {
    let absent = Finding::default();
    let finding =
        missing_theme_fixture("fixture-control", &absent).expect("missing ink must fail coverage");
    assert!(finding.contains("fixture-control") && finding.contains("not observed"));
    let observed = Finding {
        a_pixels: 1,
        b_pixels: 1,
        ..Finding::default()
    };
    assert!(missing_theme_fixture("fixture-control", &observed).is_none());
}

#[test]
fn opened_body_scope_control_cannot_credit_the_trigger_or_absent_scope() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let cases = roster();
        let mut observed = 0;
        for case in &cases {
            if !matches!(
                case.fixture_contract,
                crate::style_support::new_fixture_support::Contract::PopupBody { .. }
            ) {
                continue;
            }
            let (mut plain, rect) =
                opened_body(case, false).expect("real populated body must open");
            assert!(
                count_body_roles(&mut plain, rect, &role_keys(&brand_a())) > 0,
                "{}: body itself must consume roles",
                case.name
            );
            assert_eq!(
                count_body_roles(&mut plain, rect, &role_keys(&brand_b())),
                0,
                "{}: absent source scope cannot manufacture scoped body ink",
                case.name
            );
            observed += 1;
        }
        assert_eq!(
            observed, 6,
            "all six opener/body identities execute paired scope observations"
        );
    });
}

#[test]
fn theme_probe_palette_covers_all_roles_without_crediting_window_clear() {
    let a = role_keys(&brand_a());
    let b = role_keys(&brand_b());
    assert_eq!(a.len(), crate::style_support::roster::ROLE_NAMES.len());
    assert_eq!(b.len(), a.len());
    assert!(
        a.is_disjoint(&b),
        "a scoped role must never alias a window role"
    );
    for theme in [brand_a(), brand_b()] {
        let indicator = openapp_style::defaults::indicator(&theme);
        assert_ne!(
            indicator, theme.background,
            "derived ink must not credit window clear"
        );
        assert!(role_keys(&theme).contains(&[indicator.r(), indicator.g(), indicator.b()]));
    }
    for (name, color) in crate::style_support::roster::ROLE_NAMES
        .into_iter()
        .zip(crate::style_support::roster::roles(&brand_a()))
    {
        let rgb = [color.r(), color.g(), color.b()];
        assert_eq!(
            a.contains(&rgb),
            name != "background",
            "role observation: {name}"
        );
    }
    // The seven original fixture inputs are unchanged by completing the palette.
    assert_eq!(brand_a().primary, Color::rgb(0x13, 0x57, 0x9B));
    assert_eq!(brand_a().on_background, Color::rgb(0x68, 0xAC, 0xF0));
    assert_eq!(brand_b().on_background, Color::rgb(0xF0, 0x68, 0xAC));
}

#[test]
fn presented_surfaces_are_measured_separately_and_closed_content_cannot_pass() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let mut observed = 0;
        for case in roster() {
            if !matches!(
                case.fixture_contract,
                crate::style_support::new_fixture_support::Contract::Presented { .. }
            ) {
                continue;
            }
            let finding = probe_opened_body(&case);
            assert!(
                finding.fixture_failure.is_none()
                    && !finding.no_role_ink()
                    && !finding.scope_blind()
                    && !finding.leaks_window_brand(),
                "{}: actual presented surface scope contract failed: {finding:?}",
                case.name
            );
            observed += 1;
        }
        // ModalDialog, AboutDialog, FormDialog, and launch lane B's Alert / Confirm / Confirm (destructive).
        assert_eq!(
            observed, 6,
            "all explicit presented constructors are exercised"
        );
        let closed = Case {
            observation: ThemeObservation::RolePixels,
            name: "closed-presented-control",
            type_segment: "ModalDialog",
            nonempty_companion: None,
            fixture_contract: crate::style_support::new_fixture_support::Contract::Presented {
                observed: "ModalDialog",
            },
            build: || {
                Box::new(modal_dialog(
                    Signal::new(false),
                    openapp_widgets::text("Hidden body"),
                ))
            },
        };
        let finding = probe_opened_body(&closed);
        assert!(
            finding.fixture_failure.is_some() || finding.no_role_ink(),
            "a real but hidden modal cannot be credited as painted content: {finding:?}"
        );
    });
}
