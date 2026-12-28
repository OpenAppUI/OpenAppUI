//! w6-11: actual source reads route boolean flags through one zero-aware parser.
use std::{collections::BTreeMap, fs, path::Path};
use syn::{
    visit::{self, Visit},
    Expr,
};
#[derive(Default)]
struct Reads {
    context: String,
    reads: Vec<(String, String, String)>,
    aliases: BTreeMap<String, String>,
}
impl<'ast> Visit<'ast> for Reads {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if node.attrs.iter().any(|a| a.path().is_ident("test")) {
            return;
        }
        let previous = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_item_fn(self, node);
        self.context = previous;
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let previous = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_impl_item_fn(self, node);
        self.context = previous;
    }
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if node.ident != "tests" {
            visit::visit_item_mod(self, node);
        }
    }
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        fn uses(tree: &syn::UseTree, prefix: &str, aliases: &mut BTreeMap<String, String>) {
            match tree {
                syn::UseTree::Path(p) => uses(&p.tree, &format!("{prefix}{}::", p.ident), aliases),
                syn::UseTree::Name(n) => {
                    if prefix == "std::env::" {
                        aliases.insert(n.ident.to_string(), n.ident.to_string());
                    } else if prefix == "std::" && n.ident == "env" {
                        aliases.insert(n.ident.to_string(), "env_module".into());
                    }
                }
                syn::UseTree::Rename(r) => {
                    if prefix == "std::env::" {
                        aliases.insert(r.rename.to_string(), r.ident.to_string());
                    } else if prefix == "std::" && r.ident == "env" {
                        aliases.insert(r.rename.to_string(), "env_module".into());
                    }
                }
                syn::UseTree::Group(g) => {
                    for t in &g.items {
                        uses(t, prefix, aliases);
                    }
                }
                _ => {}
            }
        }
        uses(&node.tree, "", &mut self.aliases);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        // TokenStream formatting retains literal boundaries, so prose cannot
        // turn into an expression. Parse expression-like emitted bodies.
        if let Ok(block) = syn::parse_str::<syn::Block>(&format!("{{ {} }}", node.tokens)) {
            self.visit_block(&block);
        }
    }
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = node.func.as_ref() {
            let name = p.path.segments.last().unwrap().ident.to_string();
            let actual = self.aliases.get(&name).unwrap_or(&name);
            let kind = if matches!(actual.as_str(), "var" | "var_os")
                && (p.path.segments.iter().any(|s| s.ident == "env")
                    || self.aliases.contains_key(&name)
                    || p.path.segments.first().is_some_and(|s| {
                        self.aliases
                            .get(&s.ident.to_string())
                            .is_some_and(|v| v == "env_module")
                    })) {
                Some("raw")
            } else if name == "env_flag"
                && p.path
                    .segments
                    .first()
                    .is_some_and(|s| s.ident == "openapp_env")
            {
                Some("shared")
            } else {
                None
            };
            if let Some(kind) = kind {
                let key = match node.args.first() {
                    Some(Expr::Lit(l)) => match &l.lit {
                        syn::Lit::Str(s) => s.value(),
                        _ => "<dynamic>".into(),
                    },
                    _ => "<dynamic>".into(),
                };
                if key.starts_with("OPENAPP_") || key == "<dynamic>" {
                    self.reads.push((self.context.clone(), key, kind.into()));
                }
            }
        }
        visit::visit_expr_call(self, node);
    }
}
/// Whether the file names an environment module and one of its readers. Without
/// both, neither detector below has anything to find, so it need not be parsed.
fn may_read_the_environment(source: &str) -> bool {
    let named = |words: &[&str]| words.iter().any(|word| xtask::walk::has_word(source, word));
    named(&["env", "openapp_env"]) && named(&["var", "var_os", "env_flag"])
}
fn reads(source: &str) -> Vec<(String, String, String)> {
    if !may_read_the_environment(source) {
        return Vec::new();
    }
    let parsed = syn::parse_file(source).expect("valid framework source");
    let mut r = Reads::default();
    r.visit_file(&parsed);
    r.reads
}
fn zero_aware_site(file: &str, key: &str, context: Option<&str>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let source = fs::read_to_string(root.join(file)).unwrap();
    let selected: Vec<_> = reads(&source)
        .into_iter()
        .filter(|(ctx, k, _)| k == key && context.is_none_or(|c| ctx == c))
        .collect();
    assert!(
        !selected.is_empty(),
        "missing flag read: {file} {key} {context:?}"
    );
    assert!(selected.iter().all(|(_,_,kind)|kind=="shared"),"{file} {key} {context:?}: a present value 0 reaches the legacy reader; use the shared zero-aware flag parser: {selected:?}");
}
macro_rules! zero_site {
    ($name:ident,$file:literal,$key:literal,$ctx:expr) => {
        // SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=an existing flag read has no presence-only bypass of the shared zero-aware parser
        #[test]
        fn $name() {
            zero_aware_site($file, $key, $ctx);
        }
    };
}
zero_site!(
    a11y_strict_zero_is_off,
    "openapp-widget/src/a11y_audit.rs",
    "OPENAPP_A11Y_STRICT",
    None
);
zero_site!(
    boundary_dual_walk_zero_is_off,
    "openapp-widget/src/runtime.rs",
    "OPENAPP_BOUNDARY_DUAL_WALK",
    None
);
zero_site!(
    shadow_dual_walk_zero_is_off,
    "openapp-widget/src/shadow.rs",
    "OPENAPP_SHADOW_DUAL_WALK",
    None
);
zero_site!(
    commit_dual_walk_zero_is_off,
    "openapp-widget/src/shadow.rs",
    "OPENAPP_COMMIT_DUAL_WALK",
    None
);
zero_site!(
    ax_debug_scroll_zero_is_off,
    "openapp-widget/src/adapter_handle.rs",
    "OPENAPP_AX_DEBUG",
    Some("notify_layout_changed")
);
zero_site!(
    ax_debug_publish_zero_is_off,
    "openapp-widget/src/adapter_handle.rs",
    "OPENAPP_AX_DEBUG",
    Some("update_if_active")
);
fn sweep(
    dir: &Path,
    root: &Path,
    test_only: &std::collections::BTreeSet<std::path::PathBuf>,
    offenders: &mut Vec<String>,
) {
    for entry in fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().path();
        if file.is_dir() {
            sweep(&file, root, test_only, offenders);
        } else if file.extension().is_some_and(|e| e == "rs")
            && file != root.join("openapp-env/src/lib.rs")
        {
            if test_only.contains(&file.canonicalize().expect("source audit file")) {
                continue;
            }
            for (ctx, key, kind) in reads(&fs::read_to_string(&file).unwrap()) {
                if kind == "raw" {
                    offenders.push(format!(
                        "{}::{ctx} {key}",
                        file.strip_prefix(root).unwrap().display()
                    ));
                }
            }
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=framework OPENAPP or dynamic environment reads have one shipping reader, so per-site parsing cannot quietly return
#[test]
fn no_direct_openapp_environment_read_outside_the_reader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut offenders = Vec::new();
    let workspace_root = xtask::walk::workspace_root(root).expect("environment audit workspace");
    let workspace = xtask::roster::load(&workspace_root).expect("environment audit Cargo targets");
    let test_only = xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
        .expect("declared test-only module ancestry")
        .into_iter()
        .collect();
    for entry in fs::read_dir(root).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            sweep(&src, root, &test_only, &mut offenders);
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "direct environment readers:\n{}",
        offenders.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=synthetic direct, imported/renamed and dynamic reads are caught; comments, literals and the real shared call do not masquerade as raw reads
#[test]
fn environment_reader_detector_sees_aliases_and_ignores_prose() {
    let sample = r#"use std::env::var_os as renamed; fn probe(){let a=std::env::var("OPENAPP_ONE");let b=renamed("OPENAPP_TWO");let c=std::env::var_os(key);let d=openapp_env::env_flag("OPENAPP_THREE");} // std::env::var("OPENAPP_FAKE")
const TEXT:&str="std::env::var(\"OPENAPP_FAKE\")";"#;
    let found = reads(sample);
    assert_eq!(found.len(), 4);
    assert_eq!(found.iter().filter(|(_, _, kind)| kind == "raw").count(), 3);
    assert!(found.iter().all(|(_, key, _)| key != "OPENAPP_FAKE"));
}

#[test]
fn environment_reader_detector_catches_module_aliases_and_emitted_macro_reads() {
    let sample = r#"use std::env as e; fn probe(){let a=e::var_os("OPENAPP_ONE"); quote!{std::env::var("OPENAPP_TWO")}; quote!{"std::env::var(\"OPENAPP_FAKE\")"};}"#;
    let found = reads(sample);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found
        .iter()
        .all(|(_, key, kind)| key != "OPENAPP_FAKE" && kind == "raw"));
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=real environment reads for every registered boolean honor zero/false/off/empty and explicit default policy
#[test]
fn every_registered_flag_reads_false_values_as_off_and_restores_defaults() {
    use openapp_env::{env_flag, Default, SettingKind, SETTINGS};
    for setting in SETTINGS {
        let SettingKind::Flag { default } = setting.kind else {
            continue;
        };
        let previous = openapp_env::var_os(setting.name);
        // SAFETY: nextest gives this synchronous, thread-free test its own
        // process; no concurrent framework environment reader is running.
        unsafe { openapp_trace::test_env::remove_test_env(setting.name) };
        assert!(!env_flag(setting.name, Default::Off));
        assert_eq!(env_flag(setting.name, default), default == Default::On);
        for value in ["0", "false", "OFF", "", "  FaLsE  "] {
            unsafe { openapp_trace::test_env::set_test_env(setting.name, value) };
            assert!(
                !env_flag(setting.name, Default::Off),
                "{}={value:?}",
                setting.name
            );
            assert!(
                !env_flag(setting.name, default),
                "{} explicit value overrides default",
                setting.name
            );
        }
        for value in ["1", "true", "ON", "  TrUe  "] {
            unsafe { openapp_trace::test_env::set_test_env(setting.name, value) };
            assert!(
                env_flag(setting.name, default),
                "{}={value:?}",
                setting.name
            );
        }
        unsafe {
            match previous {
                Some(value) => openapp_trace::test_env::set_test_env(setting.name, value),
                None => openapp_trace::test_env::remove_test_env(setting.name),
            }
        };
    }
}
#[test]
fn setting_table_is_unique_and_configuration_keeps_native_values() {
    use std::collections::BTreeSet;
    let names: BTreeSet<_> = openapp_env::SETTINGS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), openapp_env::SETTINGS.len());
    assert!(openapp_env::SETTINGS.iter().all(|s| !s.meaning.is_empty()));
    let key = "OPENAPP_W611_VALUE_CONTROL";
    let previous = openapp_env::var_os(key);
    // SAFETY: isolated, synchronous nextest process, no other threads.
    unsafe { openapp_trace::test_env::set_test_env(key, "0/path with spaces") };
    assert_eq!(openapp_env::var(key).unwrap(), "0/path with spaces");
    assert_eq!(
        openapp_env::var_os(key).unwrap(),
        std::ffi::OsStr::new("0/path with spaces")
    );
    unsafe {
        match previous {
            Some(value) => openapp_trace::test_env::set_test_env(key, value),
            None => openapp_trace::test_env::remove_test_env(key),
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=unknown flag values read the declared default rather than treating presence as enablement
#[test]
fn unknown_flag_values_use_the_declared_default() {
    struct Recorder(std::sync::Mutex<Vec<String>>);
    impl log::Log for Recorder {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            self.0.lock().unwrap().push(record.args().to_string());
        }
        fn flush(&self) {}
    }
    static RECORDER: Recorder = Recorder(std::sync::Mutex::new(Vec::new()));
    log::set_logger(&RECORDER).expect("isolated nextest process has no other logger");
    log::set_max_level(log::LevelFilter::Warn);
    let key = "OPENAPP_A11Y_STRICT";
    let previous = openapp_env::var_os(key);
    for value in ["yes", "2", "typo"] {
        // SAFETY: isolated synchronous nextest process, no concurrent readers.
        unsafe { openapp_trace::test_env::set_test_env(key, value) };
        assert!(
            !openapp_env::env_flag(key, openapp_env::Default::Off),
            "{key}={value}: unknown must read default OFF"
        );
        assert!(
            openapp_env::env_flag(key, openapp_env::Default::On),
            "unknown must read default ON"
        );
        assert!(
            !openapp_env::env_flag(key, openapp_env::Default::Off),
            "repeat reads must not cache the boolean"
        );
    }
    let records = RECORDER.0.lock().unwrap();
    assert_eq!(
        records.len(),
        3,
        "one diagnostic per setting/value, not per read: {records:?}"
    );
    for value in ["yes", "2", "typo"] {
        assert!(
            records
                .iter()
                .any(|r| r.contains(key) && r.contains(value) && r.contains("default Off")),
            "unknown diagnostic must name setting/value/default: {records:?}"
        );
    }
    unsafe {
        match previous {
            Some(v) => openapp_trace::test_env::set_test_env(key, v),
            None => openapp_trace::test_env::remove_test_env(key),
        }
    };
}

#[derive(Default)]
struct PresenceReads {
    context: String,
    aliases: BTreeMap<String, String>,
    constants: BTreeMap<String, String>,
    offenders: Vec<String>,
}
impl PresenceReads {
    fn environment_read(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Call(call) => {
                let Expr::Path(path) = call.func.as_ref() else {
                    return None;
                };
                let segments: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                let last = segments.last()?;
                let full = self
                    .aliases
                    .get(last)
                    .cloned()
                    .unwrap_or_else(|| segments.join("::"));
                let module = segments.first().and_then(|s| self.aliases.get(s));
                let recognized = [
                    "std::env::var",
                    "std::env::var_os",
                    "env::var",
                    "env::var_os",
                    "openapp_env::var",
                    "openapp_env::var_os",
                ]
                .contains(&full.as_str())
                    || (module.is_some_and(|m| m == "std::env" || m == "openapp_env")
                        && matches!(last.as_str(), "var" | "var_os"));
                if !recognized {
                    return None;
                }
                let key = match call.args.first()? {
                    Expr::Lit(l) => match &l.lit {
                        syn::Lit::Str(v) => v.value(),
                        _ => return None,
                    },
                    Expr::Path(p) => self
                        .constants
                        .get(&p.path.segments.last()?.ident.to_string())
                        .cloned()
                        .unwrap_or_else(|| "<dynamic>".into()),
                    _ => "<dynamic>".into(),
                };
                Some(key)
            }
            Expr::MethodCall(call)
                if ["ok", "as_ref", "as_deref"].contains(&call.method.to_string().as_str()) =>
            {
                self.environment_read(&call.receiver)
            }
            Expr::Paren(p) => self.environment_read(&p.expr),
            _ => None,
        }
    }
}
impl<'ast> Visit<'ast> for PresenceReads {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let prior = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_item_fn(self, node);
        self.context = prior;
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let prior = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_impl_item_fn(self, node);
        self.context = prior;
    }
    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        if let Expr::Lit(l) = node.expr.as_ref() {
            if let syn::Lit::Str(v) = &l.lit {
                self.constants.insert(node.ident.to_string(), v.value());
            }
        }
        visit::visit_item_const(self, node);
    }
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        fn collect(tree: &syn::UseTree, prefix: &str, map: &mut BTreeMap<String, String>) {
            match tree {
                syn::UseTree::Path(p) => collect(&p.tree, &format!("{prefix}{}::", p.ident), map),
                syn::UseTree::Name(n) => {
                    map.insert(n.ident.to_string(), format!("{prefix}{}", n.ident));
                }
                syn::UseTree::Rename(r) => {
                    map.insert(r.rename.to_string(), format!("{prefix}{}", r.ident));
                }
                syn::UseTree::Group(g) => {
                    for t in &g.items {
                        collect(t, prefix, map)
                    }
                }
                _ => {}
            }
        }
        collect(&node.tree, "", &mut self.aliases);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if let Ok(block) = syn::parse_str::<syn::Block>(&format!("{{ {} }}", node.tokens)) {
            self.visit_block(&block);
        } else {
            use syn::parse::Parser;
            if let Ok(args) = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
                .parse2(node.tokens.clone())
            {
                for arg in &args {
                    self.visit_expr(arg);
                }
            }
        }
    }
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if ["is_ok", "is_some", "is_none", "is_err"].contains(&node.method.to_string().as_str()) {
            if let Some(key) = self.environment_read(&node.receiver) {
                self.offenders
                    .push(format!("{} {key}: {}", self.context, node.method));
            }
        }
        visit::visit_expr_method_call(self, node);
    }
}
fn presence_reads(source: &str) -> Vec<String> {
    if !may_read_the_environment(source) {
        return Vec::new();
    }
    let mut r = PresenceReads::default();
    r.visit_file(&syn::parse_file(source).unwrap());
    r.offenders
}
fn presence_sweep(dir: &Path, root: &Path, offenders: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().path();
        if file.is_dir() {
            presence_sweep(&file, root, offenders);
        } else if file.extension().is_some_and(|e| e == "rs")
            && file != root.join("openapp-env/src/lib.rs")
        {
            for site in presence_reads(&fs::read_to_string(&file).unwrap()) {
                offenders.push(format!(
                    "{}::{site}",
                    file.strip_prefix(root).unwrap().display()
                ));
            }
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=presence checks cannot bypass the flag parser anywhere, including fixtures and shared-reader wrappers
#[test]
fn no_environment_presence_check_outside_the_parser() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut offenders = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let dir = entry.unwrap().path();
        for child in ["src", "tests"] {
            let path = dir.join(child);
            if path.is_dir() {
                presence_sweep(&path, root, &mut offenders);
            }
        }
        let build = dir.join("build.rs");
        if build.exists() {
            for site in presence_reads(&fs::read_to_string(&build).unwrap()) {
                offenders.push(format!(
                    "{}::{site}",
                    build.strip_prefix(root).unwrap().display()
                ));
            }
        }
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "presence bypasses by name:\n{}",
        offenders.join("\n")
    );
}
#[test]
fn presence_detector_catches_imports_wrappers_and_macro_controls() {
    let source = r#"use std::env as e; use std::env::var as v; use openapp_env::var_os as shared; const KEY:&str="OPENAPP_FIVE"; fn probe(){ e::var_os("OPENAPP_ONE").is_some();v("OPENAPP_TWO").is_ok();shared("OPENAPP_THREE").is_none();openapp_env::var("OPENAPP_FOUR").ok().is_some();std::env::var_os(KEY).is_some();quote!{std::env::var("OPENAPP_SIX").is_ok()};let text="std::env::var(\"OPENAPP_FAKE\").is_ok()";}"#;
    let found = presence_reads(source);
    assert_eq!(found.len(), 6, "{found:?}");
    assert_eq!(
        presence_reads(r#"fn probe(){std::env::var("OTHER_FLAG").is_ok();}"#).len(),
        1,
        "the prohibition is not limited to a prefix"
    );
    assert!(presence_reads(r#"fn probe(){openapp_env::env_flag("OPENAPP_ONE");let text="std::env::var_os(\"OPENAPP_FAKE\").is_some()";}"#).is_empty());
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioral; mechanism=the live AX publisher does not panic for strict=0 and does panic for strict=1
#[test]
fn a11y_strict_zero_does_not_panic_in_the_actual_publisher() {
    use openapp_widget::{publish_ax_incremental_with_lookup_and_text, AxRelations, WindowAxState};
    use openapp_widget::{AccessibilityNode, AxItemCollection, AxRole};
    let key = "OPENAPP_A11Y_STRICT";
    let previous = openapp_env::var_os(key);
    let button = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(50).unwrap());
    let publish = || {
        let mut state = WindowAxState::new();
        state.ax_dirty_set_mut().insert(button);
        publish_ax_incremental_with_lookup_and_text(
            &mut state,
            |id| (id == button).then(|| AccessibilityNode::new(AxRole::Button)),
            |_| Vec::new(),
            |_| None,
            |_| AxRelations::default(),
            |_| None,
            |_| None::<AxItemCollection>,
            1.,
            None,
        )
    };
    // SAFETY: this synchronous nextest process has no concurrent env readers.
    unsafe { openapp_trace::test_env::set_test_env(key, "0") };
    assert!(
        std::panic::catch_unwind(publish).is_ok(),
        "strict=0 must warn without panicking"
    );
    unsafe { openapp_trace::test_env::set_test_env(key, "1") };
    // The strict audit hook is a development aid compiled under `debug_assertions` only
    // (`a11y_audit.rs`): a debug build panics for strict=1, a release build has no hook to reach.
    #[cfg(debug_assertions)]
    assert!(
        std::panic::catch_unwind(publish).is_err(),
        "strict=1 positive control must reach the actual audit hook"
    );
    #[cfg(not(debug_assertions))]
    assert!(
        std::panic::catch_unwind(publish).is_ok(),
        "strict=1 has no hook to reach in a release build"
    );
    unsafe {
        match previous {
            Some(v) => openapp_trace::test_env::set_test_env(key, v),
            None => openapp_trace::test_env::remove_test_env(key),
        }
    };
}
#[test]
fn configuration_presence_refuses_boolean_flags_and_only_three_flags_default_on() {
    use openapp_env::{Default, SettingKind, SETTINGS};
    let on: Vec<_> = SETTINGS
        .iter()
        .filter(|s| {
            s.kind
                == SettingKind::Flag {
                    default: Default::On,
                }
        })
        .map(|s| s.name)
        .collect();
    assert_eq!(
        on,
        [
            "OPENAPP_COMPACT_MEMORY",
            "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT",
            "OPENAPP_HEADLESS_DUMPS"
        ]
    );
    assert!(std::panic::catch_unwind(|| openapp_env::configured("OPENAPP_A11Y_STRICT")).is_err());
    assert!(
        std::panic::catch_unwind(|| openapp_env::configured("OPENAPP_UNREGISTERED_CONTROL"))
            .is_err()
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the configuration reader remains below geometry/signals, keeping its explicit memo-vocabulary partition honest
#[test]
fn environment_reader_stays_a_bottom_configuration_leaf() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let manifest = fs::read_to_string(root.join("openapp-env/Cargo.toml")).unwrap();
    let mut normal = false;
    let mut offending = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            normal = !line.contains("dev-dependencies") && line.contains("dependencies");
            continue;
        }
        if normal && (line.contains("openapp-") || line.contains("openapp_")) {
            offending.push(line);
        }
    }
    assert!(offending.is_empty(),"configuration leaf has a framework dependency; revise its tier and memo partition: {offending:?}");
    assert!(
        manifest.contains("log = { workspace = true }"),
        "human diagnostics use the framework log channel"
    );
}
