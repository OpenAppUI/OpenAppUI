//! Settle migration guard and exact spans for reviewing mechanical callers.
use super::w606_source_census as census;
#[test]
fn w606b5_headless_has_only_the_two_settle_semantics() {
    census::no_findings(
        "w6-06b5 retired doors",
        census::select(
            &["retired-frame-door", "retired-frame-macro-candidate"],
            |_| true,
        ),
    );
}
#[test]
fn w606b5_local_settle_helpers_are_retired() {
    census::no_findings(
        "w6-06b5 local settle helpers",
        census::select(&["local-settle-helper"], |_| true),
    );
}
#[test]
fn w606b5_census_writes_current_call_spans_and_helpers() {
    let rows: Vec<_> = census::census()
        .iter()
        .filter(|r| {
            matches!(
                r.kind.as_str(),
                "retired-frame-door"
                    | "retired-frame-call"
                    | "retired-frame-macro-candidate"
                    | "local-settle-helper"
                    | "frame-observation-helper"
            )
        })
        .collect();
    let exact:Vec<_>=rows.iter().map(|r| {
        let mut value=serde_json::json!({"kind":r.kind,"file":r.file,"line":r.line,"column":r.column,"end_line":r.end_line,"end_column":r.end_column,"owner":r.owner,"detail":r.detail});
        if r.kind=="retired-frame-call" {
            let source=std::fs::read_to_string(census::root().join(&r.file)).unwrap();
            let offset=|line:usize,column:usize|source.split('\n').take(line-1).map(|l|l.len()+1).sum::<usize>() + source.split('\n').nth(line-1).unwrap().chars().take(column).map(char::len_utf8).sum::<usize>();
            let expression=&source[offset(r.line,r.column)..offset(r.end_line,r.end_column)];
            let parsed:syn::ExprMethodCall=syn::parse_str(expression).unwrap_or_else(|e|panic!("{}: span must preserve the entire expression: {e}",r.display()));
            assert_eq!(parsed.method,r.detail,"span/source identity");value["expression"]=expression.into();
        }
        value
    }).collect();
    let dir = census::root().join("target/codex-batch7-evidence");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("settle-census.json"),
        serde_json::to_vec_pretty(&exact).unwrap(),
    )
    .unwrap();
}
#[test]
fn w606b5_controls_distinguish_driver_helpers_from_observation_and_comments() {
    let source = r#"// fn tick_n() {}
fn idle_count() -> u32 { 3 }
fn settled_count() -> u32 { work.get() }
#[test] fn settle_contract() { h.tick(); assert!(ok); }
fn renamed_settle(h: &mut H) { h.tick(); }
fn drain_until(h: &mut H) { for _ in 0..3 { h.tick(); } }
fn settle_runtime(r:&mut Runtime) {r.layout(size);}"#;
    let rows = census::inspect("tests/cases.rs", source);
    let helpers: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "local-settle-helper")
        .map(|r| r.owner.as_str())
        .collect();
    assert_eq!(
        helpers,
        vec!["renamed_settle", "drain_until", "settle_runtime"]
    );
    let producer = census::inspect(
        "crates/openapp-platform/src/headless.rs",
        "impl H {pub fn tick_n(&mut self,n:u32){}} ",
    );
    assert_eq!(
        producer
            .iter()
            .filter(|r| r.kind == "retired-frame-door")
            .count(),
        1
    );
}

#[test]
fn w606b5_unexpanded_macros_cannot_hide_retired_calls() {
    let source = r#"macro_rules! arbitrary {($name:ident,$value:expr)=>{fn $name(){let note=\"h.tick_n(3)\"; $value.tick_n(3);}}}"#;
    let source = source.replace("\\\"", "\"");
    let rows = census::inspect("tests/macros.rs", &source);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "retired-frame-macro-candidate")
            .count(),
        1
    );
}

#[test]
fn w606b5_observers_are_not_relabelled_convergence_drivers() {
    let source = r#"fn idle_pair(h:&mut H)->(Frame,Frame){ h.tick(); (before,after) }
        fn idle_proof(h:&mut H){h.tick();assert_eq!(h.frame().changed(),0);}
        fn potato(h:&mut H){for _ in 0..8 {if !h.advance_live(step).painted {break;}}}
        fn settle_image(h:&mut H)->Vec<u8>{loop {if !h.advance_live(step).painted {return h.framebuffer_rgba();}}}"#;
    let rows = census::inspect("tests/roles.rs", source);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "frame-observation-helper")
            .count(),
        2
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "local-settle-helper")
            .map(|r| r.owner.as_str())
            .collect::<Vec<_>>(),
        vec!["potato", "settle_image"]
    );
}
