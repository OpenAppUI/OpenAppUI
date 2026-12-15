//! **No widget re-alphas an ink by hand** (card `w3-03`, the card's source arm).
//!
//! `Color::rgba(x.r(), x.g(), x.b(), <literal | CONST>)` takes a colour — very
//! often the INHERITED text ink — and paints it at a private fixed alpha: a
//! rule, a hover wash, a disabled dim, a selection tint, each with its own
//! number, none of them a role. The shared derivations live in
//! `openapp_style::defaults` (`rule`, `border`, `wash`, `disabled_opacity`,
//! selection) and in `pseudo_state_paint.rs`; a widget reads those.
//!
//! The same hand re-alpha has two more spellings, both findings (card `w3-03`,
//! widened at C7): `x.with_alpha(<literal | CONST>)`, and a COMPUTED alpha
//! that scales the colour's own alpha by a FIXED fraction —
//! `(x.a() as f32 * 0.18)` inline or through a `let` — which is a fixed alpha
//! for any opaque colour (the ProgressBar track was the fill at 0.18). The
//! answer is a DECLARED `ThemeColor::RoleAlpha(role, alpha)` on the part's
//! stock style, which this reader does not see. An alpha scaled by a RUNTIME
//! factor (a variable: a state opacity) is not a finding.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// Files that own the shared derivations.
const OWNERS: &[&str] = &["pseudo_state_paint.rs"];

/// The top-level comma-separated arguments of the call whose `(` is at
/// `open` in `code`, and the index just past its `)`.
fn call_args(code: &str, open: usize) -> Option<(Vec<String>, usize)> {
    let bytes = code.as_bytes();
    let mut depth = 0usize;
    let mut args = Vec::new();
    let mut start = open + 1;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    let last = code[start..i].trim();
                    // A trailing comma leaves no argument after it.
                    if !last.is_empty() {
                        args.push(last.to_string());
                    }
                    return Some((args, i + 1));
                }
            }
            b',' if depth == 1 => {
                args.push(code[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

/// A literal or CONST alpha — but not 0 / 255: making a colour fully
/// transparent or fully opaque (a gradient's end stops, an opaque swatch of a
/// DATA colour) derives no ink.
fn is_fixed_alpha(arg: &str) -> bool {
    let a = arg.trim().trim_end_matches("_u8").trim_end_matches("u8");
    if matches!(a, "0" | "0x00" | "255" | "0xFF" | "0xff") {
        return false;
    }
    let literal = a.chars().all(|c| c.is_ascii_digit())
        || (a.starts_with("0x") && a[2..].chars().all(|c| c.is_ascii_hexdigit()));
    let last = a.rsplit("::").next().unwrap_or(a);
    let constant = !last.is_empty()
        && last.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && last
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    !a.is_empty() && (literal || constant)
}

/// A float / integer literal or a CONST path — a factor that does not vary at
/// run time.
fn is_fixed_factor(tok: &str) -> bool {
    let t = tok.trim().trim_end_matches("_f32").trim_end_matches("f32");
    let number = !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.');
    let last = t.rsplit("::").next().unwrap_or(t);
    let constant = last.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && last
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    number || constant
}

/// The fixed factor a computed alpha `expr` scales `x`'s own alpha by —
/// `(x.a() as f32 * FRAC)` — if it has one.
fn fixed_fraction_of(x: &str, expr: &str) -> Option<String> {
    if !expr.contains(&format!("{x}.a()")) || !expr.contains('*') {
        return None;
    }
    expr.split('*')
        .skip(1)
        .map(|rhs| {
            rhs.trim_start()
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':'))
                .next()
                .unwrap_or("")
                .to_string()
        })
        .find(|tok| is_fixed_factor(tok))
}

/// The expression a `let <ident> = …;` binds, the last such binding before
/// byte `before` of `code`.
fn let_binding<'a>(code: &'a str, ident: &str, before: usize) -> Option<&'a str> {
    let needle = format!("let {ident} = ");
    let at = code[..before].rfind(&needle)? + needle.len();
    let end = code[at..].find(';')? + at;
    Some(&code[at..end])
}

/// The receiver expression ending just before byte `end` of `code` (the
/// `x` of `x.with_alpha(..)`).
fn receiver_before(code: &str, end: usize) -> String {
    // A chained call may break the line before `.with_alpha`.
    let head = code[..end].trim_end();
    let start = head
        .rfind(|c: char| {
            !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '(' || c == ')')
        })
        .map_or(0, |i| i + 1);
    head[start..].trim_start_matches('.').to_string()
}

/// The hand re-alpha sites of one file: `Color::rgba(x.r(), x.g(), x.b(), a)`
/// with a fixed `a` (literal / CONST, or `x`'s alpha scaled by a fixed
/// fraction), and `x.with_alpha(<literal | CONST>)`.
fn realpha_sites(text: &str) -> Vec<(usize, String)> {
    let lines = production_lines(text);
    let mut code = String::new();
    let mut line_of = Vec::new();
    for (n, l) in &lines {
        for _ in 0..=l.len() {
            line_of.push(*n);
        }
        code.push_str(l);
        code.push('\n');
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = code[from..].find("Color::rgba(") {
        let at = from + rel;
        let open = at + "Color::rgba".len();
        from = open + 1;
        let Some((args, _)) = call_args(&code, open) else {
            continue;
        };
        if args.len() != 4 {
            continue;
        }
        let Some(x) = args[0].strip_suffix(".r()") else {
            continue;
        };
        if args[1] != format!("{x}.g()") || args[2] != format!("{x}.b()") {
            continue;
        }
        let alpha = args[3].as_str();
        if is_fixed_alpha(alpha) {
            out.push((line_of[at], format!("`{x}` re-alpha'd to `{alpha}`")));
            continue;
        }
        let bound = alpha
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            .then(|| let_binding(&code, alpha, at))
            .flatten()
            .unwrap_or(alpha);
        if let Some(frac) = fixed_fraction_of(x, bound) {
            out.push((
                line_of[at],
                format!("`{x}` re-alpha'd to the fixed fraction `{frac}` of its alpha"),
            ));
        }
    }
    let mut from = 0;
    while let Some(rel) = code[from..].find(".with_alpha(") {
        let at = from + rel;
        let open = at + ".with_alpha".len();
        from = open + 1;
        let Some((args, _)) = call_args(&code, open) else {
            continue;
        };
        if args.len() == 1 && is_fixed_alpha(&args[0]) {
            let x = receiver_before(&code, at);
            out.push((
                line_of[at],
                format!("`{x}` re-alpha'd to `{}` (`with_alpha`)", args[0]),
            ));
        }
    }
    out.sort();
    out
}

#[test]
fn no_widget_re_alphas_an_ink_to_a_fixed_alpha() {
    let mut offenders = Vec::new();
    for file in all_source_files() {
        if OWNERS.iter().any(|o| file == *o) {
            continue;
        }
        let text = fs::read_to_string(widgets_src().join(&file)).expect("read source");
        for (line, what) in realpha_sites(&text) {
            offenders.push(format!("{file}:{line}: {what}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} hand re-alpha(s) of a colour to a fixed alpha outside the shared \
         derivations — read the role instead (`defaults::rule` / `border` / `wash` / \
         `disabled_opacity` / the selection pair):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: the reader sees single- and multi-line calls, a
/// literal / hex / CONST alpha, a FIXED-fraction computed alpha (inline or
/// through a `let`) and a fixed `with_alpha`; it ignores an alpha scaled by a
/// runtime factor, a plain rgba, an opaque / transparent copy — and a
/// DECLARED `RoleAlpha` (the sanctioned spelling, card `w3-03`).
#[test]
fn control_the_realpha_reader_discriminates() {
    let src = "fn paint() {\n    let a = Color::rgba(fg.r(), fg.g(), fg.b(), 0x40);\n    let b = Color::rgba(\n        ink.r(),\n        ink.g(),\n        ink.b(),\n        RULE_ALPHA,\n    );\n    let c = Color::rgba(fg.r(), fg.g(), fg.b(), (fg.a() as f32 * 0.5) as u8);\n    let d = Color::rgba(1, 2, 3, 40);\n    let e = Color::rgba(c.r(), c.g(), c.b(), 0xFF);\n    let ta = ((base.a() as f32) * TRACK_FRAC).round() as u8;\n    let f = Color::rgba(base.r(), base.g(), base.b(), ta);\n    let g = theme.primary.with_alpha(TODAY_ALPHA);\n    let h = theme.primary.with_alpha(0xFF);\n    let oa = ((base.a() as f32) * opacity).round() as u8;\n    let i = Color::rgba(base.r(), base.g(), base.b(), oa);\n    let j = ThemeColor::RoleAlpha(ColorRole::Primary, 0x2E);\n}\n";
    let sites = realpha_sites(src);
    assert_eq!(
        sites.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        vec![2, 3, 9, 13, 14],
        "control: a literal and a CONST re-alpha (single- and multi-line), a \
         fixed-fraction computed alpha (inline and through a `let`) and a fixed \
         `with_alpha` are seen; a plain rgba, an opaque copy, an opaque \
         `with_alpha`, a runtime-scaled alpha and a declared `RoleAlpha` are not \
         ({sites:?})"
    );
}
