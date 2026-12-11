//! ===========================================================================
//! **No widget ships a BOOLEAN shorthand for a `Styled` property.**
//! ===========================================================================
//!
//! `docs/WIDGETS.md` "Convention — Styling": a style property has ONE setter,
//! the `Styled` trait method. A `pub fn <name>(self, on: bool)` that writes
//! `self.props.<property>` is a second setter, and a boolean one cannot say
//! what the trait method says:
//!
//! * `false` is not "unset". The four editors' `.underline(false)` stored
//!   `Some(TextDecoration::None)` — an explicit override that BLOCKS the
//!   inherited decoration, where the caller meant "no opinion" (the default,
//!   no call, is the only way to inherit);
//! * `true` picks one of the property's values, so the enum's other values
//!   need a second builder or are unreachable through this name.
//!
//! The shorthand is the `text_transform` shadow (tt-3) in another costume: the
//! fix is the same — delete it and let `Styled::<property>` be the one setter.
//!
//! # Detector
//!
//! Source-presence (AP#15) over PRODUCTION lines (comment-blind, the
//! `#[cfg(test)]` tail dropped) of `openapp-widgets/src`: a `pub fn` whose
//! single value parameter is a `bool` and whose body assigns `self.props.<x>`.
//! The control below feeds it both shapes, so a weakened detector fails.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// `(file:line, builder, property)` for every boolean `Styled`-property
/// shorthand in `lines`.
fn bool_style_shorthands(rel: &str, lines: &[(usize, String)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String, usize)> = None; // (line, name, brace depth)
    for (number, code) in lines {
        if let Some((start, name, depth)) = open.as_mut() {
            *depth += code.matches('{').count();
            *depth = depth.saturating_sub(code.matches('}').count());
            if let Some(rest) = code.split_once("self.props.") {
                let property: String = rest
                    .1
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                // An ASSIGNMENT to the property (not a read of it).
                if rest.1[property.len()..].trim_start().starts_with('=') {
                    out.push(format!("{rel}:{start} `{name}(bool)` sets `{property}`"));
                    open = None;
                    continue;
                }
            }
            if *depth == 0 {
                open = None;
            }
            continue;
        }
        let Some((before, after)) = code.split_once('(') else {
            continue;
        };
        let Some(name) = before.trim().strip_prefix("pub fn ") else {
            continue;
        };
        // `(mut self, <arg>: bool)` / `(self, <arg>: bool)` — one value
        // parameter, typed `bool`.
        let Some((args, _)) = after.split_once(')') else {
            continue;
        };
        let mut params = args.split(',').map(str::trim);
        let first = params.next().unwrap_or_default();
        if !(first == "self" || first == "mut self") {
            continue;
        }
        let Some(arg) = params.next() else {
            continue;
        };
        if params.next().is_some() || !arg.ends_with(": bool") {
            continue;
        }
        open = Some((
            *number,
            name.trim().to_string(),
            code.matches('{').count() - code.matches('}').count(),
        ));
    }
    out
}

#[test]
fn no_widget_ships_a_bool_shorthand_for_a_styled_property() {
    let mut offenders: Vec<String> = Vec::new();
    for rel in all_source_files() {
        let text = std::fs::read_to_string(widgets_src().join(&rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        offenders.extend(bool_style_shorthands(&rel, &production_lines(&text)));
    }
    assert!(
        offenders.is_empty(),
        "{} boolean shorthand(s) for a `Styled` property — a second setter whose \
         `false` arm stores an explicit value and BLOCKS the inherited one \
         (WIDGETS.md \"Convention — Styling\": one property, one setter). Delete \
         each and let `Styled::<property>` be the setter:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The detector flags a boolean shorthand and passes the shapes that are not
/// one: a `Styled`-property setter that takes the property's TYPE, a boolean
/// builder that touches no style property, and a boolean parameter next to
/// another argument.
#[test]
fn detector_flags_bool_style_shorthands_and_passes_the_others() {
    let src = r#"
    pub fn underline(mut self, on: bool) -> Self {
        self.props.text_decoration = Some(MaybeSignal::value(if on { U } else { N }));
        self
    }
    pub fn text_decoration(mut self, d: impl Into<MaybeSignal<TextDecoration>>) -> Self {
        self.props.text_decoration = Some(d.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.is_disabled = MaybeSignal::value(on);
        self
    }
    pub fn secure(mut self, on: bool, mask: char) -> Self {
        self.props.text_transform = Some(mask.into());
        self
    }
    pub fn reads_a_prop(mut self, on: bool) -> Self {
        let _ = self.props.text_decoration.clone();
        let _ = on;
        self
    }
"#;
    let found = bool_style_shorthands("probe.rs", &production_lines(src));
    assert_eq!(
        found.len(),
        1,
        "exactly the `underline(bool)` shape is a boolean style shorthand; got {found:?}"
    );
    assert!(found[0].contains("`underline(bool)` sets `text_decoration`"));
}
