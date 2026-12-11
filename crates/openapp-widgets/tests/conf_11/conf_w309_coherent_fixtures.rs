//! w3-09: golden fixtures must share the runtime's prepare/paint entry point,
//! and a hand-built PaintCtx must derive both theme channels from one Theme.
//! Findings name source locations; there is no grandfathered offender list.
use std::path::{Path, PathBuf};
fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            stack.extend(std::fs::read_dir(p).unwrap().map(|e| e.unwrap().path()));
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
    out.sort();
    out
}
// Mask comments and string contents, retaining byte positions/newlines for reports.
// String fixtures used by the detector controls are not executable source sites.
fn code(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`) — comments AND literals
    // blanked (`code()`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .code()
        .to_owned()
}
fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
fn functions(s: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = s[from..].find("fn ") {
        let start = from + at;
        let Some(open) = s[start..].find('{').map(|o| o + start) else {
            break;
        };
        let mut depth = 1;
        let mut end = open + 1;
        while end < s.len() && depth > 0 {
            match s.as_bytes()[end] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        out.push((start, &s[start..end]));
        from = end;
    }
    out
}
fn arguments(s: &str) -> Vec<&str> {
    let mut args = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                args.push(&s[start..i]);
                break;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                args.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    args
}
fn theme_offenders(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for (start, body) in functions(s) {
        let c = compact(body);
        for (at, _) in c.match_indices("PaintCtx::new(") {
            let prefix = &c[..at];
            let rest = &c[at..];
            let args = arguments(&rest["PaintCtx::new(".len()..]);
            let Some(computed) = args.get(1) else {
                out.push(start);
                continue;
            };
            let binding = computed.trim_end_matches(".clone()");
            let expr = if computed.starts_with("ComputedStyle::from_theme(") {
                Some(*computed)
            } else {
                let assignment = format!("let{binding}=");
                prefix
                    .rsplit_once(&assignment)
                    .and_then(|(_, tail)| tail.split(';').next())
            };
            let theme = expr
                .and_then(|e| e.strip_prefix("ComputedStyle::from_theme("))
                .and_then(|e| e.split(')').next())
                .map(|e| e.trim_start_matches('&'));
            let ctx = prefix
                .rsplit("let")
                .next()
                .and_then(|e| e.split_once('='))
                .map(|(name, _)| name.trim_start_matches("mut"));
            let coherent = theme.zip(ctx).is_some_and(|(theme, ctx)| {
                !theme.is_empty()
                    && !ctx.is_empty()
                    && ["std::rc::Rc", "Rc"].iter().any(|rc| {
                        rest.contains(&format!(
                            "{ctx}={ctx}.with_app_theme({rc}::new({theme}.clone()))"
                        ))
                    })
            });
            if !coherent {
                out.push(start);
            }
        }
    }
    out
}
fn raw_golden_paints(s: &str) -> Vec<usize> {
    if !s.contains("assert_golden") {
        return Vec::new();
    }
    // The agreed remedy is one fixture entry point that prepares then paints.
    // A raw widget paint in a golden file bypasses that entry point even if a
    // neighbouring test or some other widget happened to prepare geometry.
    s.match_indices(".paint(").map(|(i, _)| i).collect()
}
#[test]
fn golden_harnesses_use_the_shared_prepare_then_paint_entry_point() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut offenders = Vec::new();
    for p in files(&root) {
        let s = code(&std::fs::read_to_string(&p).unwrap());
        let c = compact(&s);
        if !c.contains("assert_golden") {
            continue;
        }
        for (at, _) in s.match_indices(".paint(") {
            offenders.push(format!(
                "{}:{} raw widget paint bypasses shared prepare/paint",
                p.strip_prefix(&root).unwrap().display(),
                s[..at].bytes().filter(|b| *b == b'\n').count() + 1
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "golden geometry is not guaranteed prepared:\n{}",
        offenders.join("\n")
    );
}
#[test]
fn handwritten_test_paint_contexts_derive_both_channels_from_one_theme() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut offenders = Vec::new();
    for p in files(&root) {
        let s = code(&std::fs::read_to_string(&p).unwrap());
        for at in theme_offenders(&s) {
            offenders.push(format!("{}:{} PaintCtx channels have no same-Theme construction proof; use themed_paint_ctx",p.strip_prefix(&root).unwrap().display(),s[..at].bytes().filter(|b|*b==b'\n').count()+1));
        }
    }
    assert!(
        offenders.is_empty(),
        "incoherent or independently supplied test theme channels:\n{}",
        offenders.join("\n")
    );
}
#[test]
fn scanner_controls_reject_wrong_theme_and_unprepared_golden() {
    let bad="fn render(){let computed=ComputedStyle::from_theme(&dark);let ctx=PaintCtx::new(p,computed,1.0,id,arena);ctx=ctx.with_app_theme(Rc::new(light.clone()));w.paint(ctx,bounds);assert_golden();}";
    assert_eq!(theme_offenders(bad).len(), 1);
    assert_eq!(raw_golden_paints(bad).len(), 1);
    let good="fn render(){let ctx=PaintCtx::new(p,ComputedStyle::from_theme(theme),1.0,id,arena);ctx=ctx.with_app_theme(Rc::new(theme.clone()));}";
    assert!(theme_offenders(good).is_empty());
    let alias="fn render(){let computed=ComputedStyle::from_theme(&theme);let mut ctx=PaintCtx::new(p,computed.clone(),1.0,id,arena);ctx=ctx.with_app_theme(std::rc::Rc::new(theme.clone()));}";
    assert!(theme_offenders(alias).is_empty());
    let helper="fn render(){let ctx=themed_paint_ctx(p,theme,1.0,id,arena);paint_prepared_fixture(w,ctx,bounds);assert_golden();}";
    assert!(theme_offenders(helper).is_empty());
    assert!(raw_golden_paints(helper).is_empty());
    let decoy = r##"// w.paint(ctx,bounds); assert_golden();
 fn control(){let text="PaintCtx::new(wrong)";let raw=r#"w.paint(ctx,bounds); assert_golden();"#;}"##;
    assert!(theme_offenders(&code(decoy)).is_empty());
    assert!(raw_golden_paints(&code(decoy)).is_empty());
}

#[test]
fn scanner_ignores_its_own_string_and_character_literals() {
    let masked = code(include_str!("conf_w309_coherent_fixtures.rs"));
    assert!(
        raw_golden_paints(&masked).is_empty(),
        "detector fixture strings are not executable paint sites"
    );
    assert!(
        theme_offenders(&masked).is_empty(),
        "detector fixture strings are not PaintCtx construction sites"
    );
}
