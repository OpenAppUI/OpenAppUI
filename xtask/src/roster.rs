//! Cargo metadata owns the workspace member, target and source roster.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, OnceLock},
};

/// One Cargo workspace member, with Cargo's complete target and feature data.
#[derive(Clone)]
pub struct Member {
    /// Cargo package identity, kept opaque.
    pub id: String,
    /// Package name used by Cargo/nextest.
    pub name: String,
    /// Absolute member directory.
    pub directory: PathBuf,
    /// Parsed Cargo target records (including required features).
    pub targets: Vec<Value>,
    /// Parsed package feature definitions.
    pub features: Value,
    /// Whether the package may be published.
    pub published: bool,
}
/// The immutable roster read once per workspace and tool process.
pub struct Workspace {
    /// Canonical workspace root.
    pub root: PathBuf,
    /// All workspace members, sorted by manifest path.
    pub members: Vec<Member>,
    /// The complete metadata record used by feature-world inventory.
    pub metadata: Value,
}
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn field<'a>(value: &'a Value, name: &str) -> io::Result<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("metadata requires string {name}")))
}
/// Parse a supplied Cargo snapshot; fixtures use the same validation as discovery.
pub fn from_metadata(root: &Path, metadata: Value) -> io::Result<Workspace> {
    let root = root.canonicalize()?;
    let reported = PathBuf::from(field(&metadata, "workspace_root")?).canonicalize()?;
    if root != reported {
        return Err(invalid(
            "metadata workspace root differs from requested root",
        ));
    }
    let ids = metadata
        .get("workspace_members")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("missing workspace_members"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid("non-string member id"))
        })
        .collect::<io::Result<BTreeSet<_>>>()?;
    if ids.is_empty() {
        return Err(invalid("empty workspace member roster"));
    }
    if metadata["workspace_members"]
        .as_array()
        .expect("validated members")
        .len()
        != ids.len()
    {
        return Err(invalid("duplicate workspace member id"));
    }
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("missing packages"))?;
    let mut members = Vec::new();
    let mut seen = BTreeSet::new();
    for package in packages {
        let id = field(package, "id")?;
        if !ids.contains(id) {
            continue;
        }
        if !seen.insert(id.to_owned()) {
            return Err(invalid(format!("duplicate package {id}")));
        }
        let manifest = PathBuf::from(field(package, "manifest_path")?).canonicalize()?;
        let directory = manifest
            .parent()
            .ok_or_else(|| invalid("manifest without parent"))?
            .to_path_buf();
        if !directory.starts_with(&root) {
            return Err(invalid(format!(
                "workspace member outside root: {}",
                directory.display()
            )));
        }
        let mut targets = package
            .get("targets")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("missing targets"))?
            .clone();
        if targets.is_empty() {
            return Err(invalid("workspace member has no targets"));
        }
        for target in &mut targets {
            let reported = PathBuf::from(field(target, "src_path")?);
            if fs::symlink_metadata(&reported)?.file_type().is_symlink() {
                return Err(invalid("target source is a symlink"));
            }
            let path = reported.canonicalize()?;
            target["src_path"] = json!(path);
            if !path.starts_with(&directory) || !path.is_file() {
                return Err(invalid(format!(
                    "missing/outside target source: {}",
                    path.display()
                )));
            }
            field(target, "name")?;
            if target.get("kind").and_then(Value::as_array).is_none() {
                return Err(invalid("target without kind"));
            }
        }
        members.push(Member {
            id: id.to_owned(),
            name: field(package, "name")?.to_owned(),
            directory,
            targets,
            features: {
                let features = package
                    .get("features")
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("missing/non-object feature definitions"))?;
                for values in features.values() {
                    if !values
                        .as_array()
                        .is_some_and(|values| values.iter().all(Value::is_string))
                    {
                        return Err(invalid("feature definition must be an array of strings"));
                    }
                }
                json!(features)
            },
            published: package.get("publish") != Some(&json!([])),
        });
    }
    if seen != ids {
        return Err(invalid("metadata omitted a workspace member package"));
    }
    members.sort_by(|a, b| a.directory.cmp(&b.directory));
    Ok(Workspace {
        root,
        members,
        metadata,
    })
}
static WORKSPACES: OnceLock<Mutex<BTreeMap<PathBuf, Arc<Workspace>>>> = OnceLock::new();
/// Discover Cargo metadata once; OPENAPP_CARGO preserves a host's slot wrapper
/// when cargo run supplies its own CARGO environment to the child executable.
pub fn load(root: &Path) -> io::Result<Arc<Workspace>> {
    let root = root.canonicalize()?;
    let cache = WORKSPACES.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut cache = cache
        .lock()
        .map_err(|_| invalid("workspace roster lock poisoned"))?;
    if let Some(found) = cache.get(&root) {
        return Ok(Arc::clone(found));
    }
    let cargo = std::env::var_os("OPENAPP_CARGO")
        .or_else(|| std::env::var_os("CARGO"))
        .unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(&root)
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .output()?;
    if !output.status.success() {
        return Err(invalid(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let metadata = serde_json::from_slice(&output.stdout)
        .map_err(|error| invalid(format!("cargo metadata JSON: {error}")))?;
    let found = Arc::new(from_metadata(&root, metadata)?);
    cache.insert(root, Arc::clone(&found));
    Ok(found)
}
impl Workspace {
    /// Every metadata member with a real test directory, including examples.
    pub fn test_directories(&self) -> io::Result<Vec<(PathBuf, String)>> {
        let mut out = Vec::new();
        for member in &self.members {
            match fs::symlink_metadata(member.directory.join("tests")) {
                Ok(metadata) if metadata.is_dir() => {
                    let relative = member
                        .directory
                        .strip_prefix(&self.root)
                        .expect("validated member root");
                    let relative = if relative.as_os_str().is_empty() {
                        ".".to_owned()
                    } else {
                        crate::rel_posix(relative)
                    };
                    out.push((member.directory.clone(), relative));
                }
                Ok(_) => return Err(invalid("member tests is not a directory")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(out)
    }
    /// All Rust inputs under member source/test/bench directories and explicit
    /// target paths. One walker handles every domain and reports filesystem errors.
    pub fn source_files(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = BTreeSet::new();
        for member in &self.members {
            for name in ["src", "tests", "benches"] {
                let directory = member.directory.join(name);
                match fs::metadata(&directory) {
                    Ok(_) => {
                        let mut found = Vec::new();
                        crate::walk::collect_rs_files(&directory, &mut found)?;
                        paths.extend(found);
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
            for target in &member.targets {
                let source = PathBuf::from(field(target, "src_path")?);
                paths.insert(source.clone());
                // A custom target may put its modules outside src/tests/benches.
                // Reuse the same target graph instead of silently dropping them.
                if !["src", "tests", "benches"]
                    .iter()
                    .any(|name| source.starts_with(member.directory.join(name)))
                {
                    paths.extend(
                        crate::feature_test_inventory::target_sources(&self.root, target)
                            .map_err(invalid)?,
                    );
                }
            }
        }
        Ok(paths.into_iter().collect())
    }
    /// Select members by domain, without a second handwritten directory roster.
    pub fn member_sources(&self, accept: impl Fn(&Member) -> bool) -> io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        for member in self.members.iter().filter(|member| accept(member)) {
            let source = member.directory.join("src");
            match fs::metadata(&source) {
                Ok(_) => crate::walk::collect_rs_files(&source, &mut out)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        out.sort();
        out.dedup();
        Ok(out)
    }
    /// JSON transport used by the Python fold/gate/group consumers.
    pub fn to_json(&self) -> io::Result<Value> {
        let sources = self.source_files()?;
        let standalone = self.standalone()?;
        let mut references = sources.clone();
        for (directory, extensions) in [
            ("scripts", vec!["py", "sh", "toml", "txt", "json"]),
            (".config", vec!["toml"]),
            (".github", vec!["yml", "yaml"]),
        ] {
            let directory = self.root.join(directory);
            match fs::metadata(&directory) {
                Ok(_) => crate::walk::collect_files(&directory, &extensions, &mut references)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        references.sort();
        references.dedup();
        let executable = std::env::current_exe()?;
        Ok(
            json!({"schema_version":1,"executable":executable,"rewrite_files":references.iter().map(|path|crate::rel_posix(path.strip_prefix(&self.root).expect("reference root"))).collect::<Vec<_>>(),"test_directories":self.test_directories()?.iter().map(|(_,relative)|relative).collect::<Vec<_>>(),
            "standalone":standalone.iter().map(|file|json!({"path":file.path,"member":file.member,"stem":file.stem,"reasons":file.reasons})).collect::<Vec<_>>(),"root":self.root,"members":self.members.iter().map(|member|json!({
            "id":member.id,"name":member.name,"directory":member.directory.strip_prefix(&self.root).expect("validated root"),
            "targets":member.targets,"features":member.features,"published":member.published})).collect::<Vec<_>>(),
            "sources":sources.iter().map(|path|crate::rel_posix(path.strip_prefix(&self.root).expect("member source"))).collect::<Vec<_>>() }),
        )
    }
}

/// A standalone file and the existing rule(s) that keep it standalone.
#[derive(Clone)]
pub struct Standalone {
    /// Workspace-relative source path.
    pub path: String,
    /// Member directory relative to the workspace.
    pub member: String,
    /// Source stem accepted by the fold frontend.
    pub stem: String,
    /// Empty means this file must be folded; scheduling is not an exemption.
    pub reasons: Vec<String>,
}
fn binary_names(filter: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = filter;
    while let Some((_, tail)) = rest.split_once("binary(") {
        let Some((name, after)) = tail.split_once(')') else {
            break;
        };
        let name = name.trim().trim_start_matches('=');
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        {
            names.insert(name.to_owned());
        }
        rest = after;
    }
    names
}
fn manual_binary_names(root: &Path) -> io::Result<BTreeSet<String>> {
    let path = root.join(".config/nextest.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error),
    };
    let config: toml::Table = text
        .parse()
        .map_err(|error| invalid(format!("{}: {error}", path.display())))?;
    let mut names = BTreeSet::new();
    if let Some(profiles) = config.get("profile").and_then(toml::Value::as_table) {
        for profile in profiles.values() {
            let profile = profile
                .as_table()
                .ok_or_else(|| invalid("nextest profile must be a table"))?;
            if let Some(filter) = profile.get("default-filter").and_then(toml::Value::as_str) {
                names.extend(binary_names(filter));
            }
            if let Some(overrides) = profile.get("overrides") {
                for value in overrides
                    .as_array()
                    .ok_or_else(|| invalid("nextest overrides must be an array"))?
                {
                    let item = value
                        .as_table()
                        .ok_or_else(|| invalid("nextest override must be a table"))?;
                    let scheduling_only = item.get("test-group").and_then(toml::Value::as_str)
                        == Some("cargo-subprocess")
                        && item
                            .keys()
                            .all(|key| matches!(key.as_str(), "filter" | "test-group"));
                    if !scheduling_only
                        && let Some(filter) = item.get("filter").and_then(toml::Value::as_str)
                    {
                        names.extend(binary_names(filter));
                    }
                }
            }
        }
    }
    Ok(names)
}
fn has_path(value: &str, needle: &str, root_member: bool) -> bool {
    let value = value.replace('\\', "/");
    value.match_indices(needle).any(|(at, _)| {
        let before = at.checked_sub(1).map(|index| value.as_bytes()[index]);
        let after = value.as_bytes().get(at + needle.len()).copied();
        before.is_none_or(|byte| {
            !byte.is_ascii_alphanumeric()
                && !matches!(byte, b'_' | b'-')
                && (!root_member || byte != b'/')
        }) && after
            .is_none_or(|byte| !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b'-' | b'.'))
    })
}
impl Workspace {
    /// One five-rule classification shared by folding and the Rust ship gate.
    pub fn standalone(&self) -> io::Result<Vec<Standalone>> {
        let manual = manual_binary_names(&self.root)?;
        let sources = self
            .source_files()?
            .into_iter()
            .map(|path| {
                let source = crate::walk::read_source(&path)?;
                Ok((path, source.string_values()))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for (directory, relative) in self.test_directories()? {
            let manifest: toml::Table = fs::read_to_string(directory.join("Cargo.toml"))?
                .parse()
                .map_err(|error| invalid(format!("manifest: {error}")))?;
            let mut declared = BTreeSet::new();
            if let Some(tests) = manifest.get("test") {
                for test in tests
                    .as_array()
                    .ok_or_else(|| invalid("manifest test must be an array"))?
                {
                    let test = test
                        .as_table()
                        .ok_or_else(|| invalid("manifest test must be a table"))?;
                    let name = test
                        .get("name")
                        .and_then(toml::Value::as_str)
                        .ok_or_else(|| invalid("test without name"))?;
                    declared.insert(
                        test.get("path")
                            .and_then(toml::Value::as_str)
                            .unwrap_or(&format!("tests/{name}.rs"))
                            .to_owned(),
                    );
                }
            }
            for entry in fs::read_dir(directory.join("tests"))? {
                let entry = entry?;
                let path = entry.path();
                if entry.file_type()?.is_dir()
                    || path.extension().and_then(|x| x.to_str()) != Some("rs")
                {
                    continue;
                }
                let source = crate::walk::read_source(&path)?;
                let stem = path
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .ok_or_else(|| invalid("non-UTF8 test stem"))?
                    .to_owned();
                let name = path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .ok_or_else(|| invalid("non-UTF8 test name"))?;
                let compact = source.code().split_whitespace().collect::<String>();
                let mut reasons = Vec::new();
                if declared.contains(&format!("tests/{name}")) {
                    reasons.push("declared-test-target".into());
                }
                if manual.contains(&stem) {
                    reasons.push("manual-nextest-binary".into());
                }
                if compact.contains("trybuild::") || compact.contains("TestCases::new") {
                    reasons.push("trybuild-driver".into());
                }
                if compact.contains("file!()")
                    || source
                        .code()
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|token| token == "current_exe")
                {
                    reasons.push("location-sensitive".into());
                }
                let root_member = relative == ".";
                let needle = if root_member {
                    format!("tests/{name}")
                } else {
                    format!(
                        "{}/tests/{name}",
                        directory
                            .file_name()
                            .expect("member directory")
                            .to_string_lossy()
                    )
                };
                if sources.iter().any(|(other, values)| {
                    self.members
                        .iter()
                        .filter(|member| other.starts_with(&member.directory))
                        .max_by_key(|member| member.directory.components().count())
                        .is_some_and(|member| member.directory != directory)
                        && values
                            .iter()
                            .any(|value| has_path(value, &needle, root_member))
                }) {
                    reasons.push("external-source-path".into());
                }
                out.push(Standalone {
                    path: crate::rel_posix(path.strip_prefix(&self.root).expect("member source")),
                    member: relative.clone(),
                    stem,
                    reasons,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }
}

/// The one test module of a target that starts Cargo, when `spawning` is a
/// module file beside the target's `main.rs` and no other source names it. Its
/// tests alone need the serial group; the rest of the target runs in parallel.
fn lone_spawning_module(root: &Path, spawning: &[PathBuf], sources: &[PathBuf]) -> Option<String> {
    let [module] = spawning else { return None };
    if root.file_name()? != "main.rs" || root.parent()? != module.parent()? || module == root {
        return None;
    }
    let name = module.file_stem()?.to_str()?.to_owned();
    let call = format!("{name}::");
    let shared = sources
        .iter()
        .filter(|source| *source != module)
        .any(|source| !fs::read_to_string(source).is_ok_and(|text| !text.contains(&call)));
    (!shared).then_some(name)
}

/// Whether a source contains a real Cargo/trybuild subprocess constructor.
/// Syn sees code, so comments and quoted fixture programs cannot enroll a binary.
pub fn cargo_subprocess_source(source: &str) -> io::Result<bool> {
    use syn::visit::{self, Visit};
    fn cargo_program(expression: &syn::Expr, bindings: &BTreeSet<String>) -> bool {
        match expression {
            syn::Expr::Lit(value)=>matches!(&value.lit,syn::Lit::Str(value) if value.value()=="cargo" || value.value().ends_with("/cargo")),
            syn::Expr::Path(value)=>value.path.get_ident().is_some_and(|name|bindings.contains(&name.to_string())),
            syn::Expr::Macro(value)=>value.mac.path.segments.last().is_some_and(|name|matches!(name.ident.to_string().as_str(),"env"|"option_env"))
                && syn::parse2::<syn::LitStr>(value.mac.tokens.clone()).is_ok_and(|value|value.value()=="CARGO" || value.value()=="OPENAPP_CARGO"),
            syn::Expr::Call(value)=> {
                matches!(&*value.func,syn::Expr::Path(path) if path.path.segments.last().is_some_and(|name|matches!(name.ident.to_string().as_str(),"var"|"var_os")))
                    && value.args.iter().any(|arg|matches!(arg,syn::Expr::Lit(value) if matches!(&value.lit,syn::Lit::Str(value) if value.value()=="CARGO" || value.value()=="OPENAPP_CARGO")))
            },
            syn::Expr::MethodCall(value)=>cargo_program(&value.receiver,bindings),
            syn::Expr::Reference(value)=>cargo_program(&value.expr,bindings),
            syn::Expr::Paren(value)=>cargo_program(&value.expr,bindings),
            _=>false,
        }
    }
    #[derive(Default)]
    struct Commands {
        bindings: BTreeSet<String>,
        found: bool,
    }
    impl<'ast> Visit<'ast> for Commands {
        fn visit_local(&mut self, local: &'ast syn::Local) {
            if let (syn::Pat::Ident(name), Some(init)) = (&local.pat, &local.init)
                && cargo_program(&init.expr, &self.bindings)
            {
                self.bindings.insert(name.ident.to_string());
            }
            visit::visit_local(self, local);
        }
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                let parts = path
                    .path
                    .segments
                    .iter()
                    .map(|part| part.ident.to_string())
                    .collect::<Vec<_>>();
                if parts.ends_with(&["Command".to_owned(), "new".to_owned()])
                    && call
                        .args
                        .first()
                        .is_some_and(|arg| cargo_program(arg, &self.bindings))
                {
                    self.found = true;
                }
                if parts.ends_with(&["TestCases".to_owned(), "new".to_owned()]) {
                    self.found = true;
                }
            }
            visit::visit_expr_call(self, call);
        }
    }
    let parsed = syn::parse_file(source)
        .map_err(|error| invalid(format!("cargo-subprocess source parse: {error}")))?;
    let mut visitor = Commands::default();
    visitor.visit_file(&parsed);
    Ok(visitor.found)
}
impl Workspace {
    /// Generate the serialized Cargo group from registered targets and their
    /// module graph; a scheduling entry is never a standalone exemption.
    pub fn cargo_subprocess_targets(&self) -> io::Result<Vec<Value>> {
        let mut out = Vec::new();
        let mut classified = BTreeMap::new();
        for member in &self.members {
            for target in &member.targets {
                if target.get("test") != Some(&Value::Bool(true)) {
                    continue;
                }
                let sources = crate::feature_test_inventory::target_sources(&self.root, target)
                    .map_err(invalid)?;
                let mut spawning = Vec::new();
                for source in &sources {
                    let found = if let Some(found) = classified.get(source) {
                        *found
                    } else {
                        let input = crate::walk::read_source(source)?;
                        let found = cargo_subprocess_source(input.original())?;
                        classified.insert(source.clone(), found);
                        found
                    };
                    if found {
                        spawning.push(source.clone());
                    }
                }
                if !spawning.is_empty() {
                    let module = target["src_path"].as_str().and_then(|path| {
                        lone_spawning_module(
                            &Path::new(path).canonicalize().ok()?,
                            &spawning,
                            &sources,
                        )
                    });
                    let spawning = spawning
                        .iter()
                        .map(|source| {
                            Ok(crate::rel_posix(
                                source
                                    .strip_prefix(&self.root)
                                    .map_err(|error| invalid(error.to_string()))?,
                            ))
                        })
                        .collect::<io::Result<Vec<_>>>()?;
                    out.push(json!({"package":member.name,"target":target["name"],"kind":target["kind"],"sources":spawning,"serial_module":module}));
                }
            }
        }
        out.sort_by_key(Value::to_string);
        Ok(out)
    }
    /// Stable generated nextest override. Manual overrides remain separate.
    pub fn cargo_subprocess_override(&self) -> io::Result<String> {
        let targets = self.cargo_subprocess_targets()?;
        let filters = targets
            .iter()
            .map(|target| {
                let module = target["serial_module"]
                    .as_str()
                    .map(|name| format!(" and test(/^{name}::/)"))
                    .unwrap_or_default();
                format!(
                    "(package(={}) and binary(={}){module})",
                    target["package"].as_str().expect("package name"),
                    target["target"].as_str().expect("target name")
                )
            })
            .collect::<Vec<_>>();
        let mut out = String::from("# BEGIN GENERATED cargo-subprocess (xtask nextest-groups)\n");
        if !filters.is_empty() {
            out.push_str("[[profile.default.overrides]]\nfilter = \"\"\"\n    ");
            out.push_str(&filters.join("\n    or "));
            out.push_str("\n\"\"\"\ntest-group = 'cargo-subprocess'\n");
        }
        out.push_str("# END GENERATED cargo-subprocess\n");
        Ok(out)
    }
}

/// Collect an audit domain through Cargo's enrolled source roots and the one
/// walker. A directory on disk cannot silently stand in for an absent member.
pub fn collect_rs_files(directory: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let root = crate::walk::workspace_root(directory)?;
    let roster = load(&root)?;
    let canonical = directory.canonicalize()?;
    let mut paths = Vec::new();
    crate::walk::collect_rs_files(&canonical, &mut paths)?;
    let roots = roster
        .members
        .iter()
        .flat_map(|member| ["src", "tests", "benches"].map(|name| member.directory.join(name)))
        .collect::<Vec<_>>();
    let targets = roster
        .members
        .iter()
        .flat_map(|member| member.targets.iter())
        .map(|target| PathBuf::from(target["src_path"].as_str().expect("validated source")))
        .collect::<BTreeSet<_>>();
    let standalone = standalone_workspaces(&root)?;
    let mut custom = None;
    for path in paths {
        if standalone
            .iter()
            .any(|directory| path.starts_with(directory))
        {
            continue;
        }
        let registered = roots.iter().any(|root| path.starts_with(root)) || targets.contains(&path);
        if !registered {
            if custom.is_none() {
                custom = Some(roster.source_files()?.into_iter().collect::<BTreeSet<_>>());
            }
            if !custom.as_ref().expect("source graph").contains(&path) {
                return Err(invalid(format!(
                    "audit source is outside Cargo enrollment: {}",
                    path.display()
                )));
            }
        }
        out.push(
            directory.join(
                path.strip_prefix(&canonical)
                    .map_err(|error| invalid(error.to_string()))?,
            ),
        );
    }
    Ok(())
}

/// Directories the root manifest's `[workspace] exclude` lists that are
/// workspaces of their own (e.g. an example `dx` hot-patches, which cannot
/// live inside this workspace): Cargo never enrolls them, so no audit domain
/// reaches into them. An excluded directory WITHOUT its own `[workspace]` is
/// not exempt.
pub fn standalone_workspaces(root: &Path) -> io::Result<Vec<PathBuf>> {
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?
        .parse()
        .map_err(|error: toml::de::Error| invalid(error.to_string()))?;
    let excluded = manifest
        .get("workspace")
        .and_then(|w| w.get("exclude"))
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for entry in excluded.iter().filter_map(|entry| entry.as_str()) {
        let directory = root.join(entry);
        let Ok(text) = fs::read_to_string(directory.join("Cargo.toml")) else {
            continue;
        };
        let own: toml::Table = text.parse().map_err(|error: toml::de::Error| {
            invalid(format!("{}: {error}", directory.display()))
        })?;
        if own.contains_key("workspace") {
            out.push(directory.canonicalize()?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=only an excluded directory that is its own workspace leaves the audit domain; an excluded plain package or an unlisted workspace stays in
    #[test]
    fn only_excluded_standalone_workspaces_leave_the_audit_domain() {
        let root = std::env::temp_dir().join(format!(
            "openapp-roster-standalone-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        for path in ["own", "plain", "unlisted"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=[]\nexclude=['own','plain','missing']\n",
        )
        .unwrap();
        fs::write(
            root.join("own/Cargo.toml"),
            "[package]\nname='own'\nversion='0.1.0'\n[workspace]\n",
        )
        .unwrap();
        fs::write(
            root.join("plain/Cargo.toml"),
            "[package]\nname='plain'\nversion='0.1.0'\n",
        )
        .unwrap();
        fs::write(
            root.join("unlisted/Cargo.toml"),
            "[package]\nname='unlisted'\nversion='0.1.0'\n[workspace]\n",
        )
        .unwrap();
        assert_eq!(
            standalone_workspaces(&root).unwrap(),
            vec![root.join("own").canonicalize().unwrap()]
        );
        fs::remove_dir_all(root).unwrap();
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=all five standalone reasons are lexical/TOML rules on one Cargo snapshot, while quoted/commented lookalikes and generated scheduling confer no exemption
    #[test]
    fn standalone_rules_distinguish_real_reasons_from_lookalikes() {
        let root = std::env::temp_dir().join(format!(
            "openapp-roster-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        for path in ["src", "tests", "other", "other/src", ".config"] {
            fs::create_dir(root.join(path)).unwrap();
        }
        fs::write(root.join("Cargo.toml"),"[package]\nname='root'\nversion='0.1.0'\n[workspace]\nmembers=['other']\n[[test]]\nname='declared'\npath='tests/declared.rs'\n").unwrap();
        fs::write(
            root.join("other/Cargo.toml"),
            "[package]\nname='other'\nversion='0.1.0'\n",
        )
        .unwrap();
        fs::write(root.join("src/lib.rs"), "pub fn root() {}\n").unwrap();
        fs::write(root.join("other/src/lib.rs"),"const PIN:&str=\"tests/pinned.rs\"; // tests/ordinary.rs\nconst PROSE:&str=\"unrelated\"; /* \"tests/ordinary.rs\" */\n").unwrap();
        for (name,source) in [
            ("ordinary","// trybuild::TestCases::new(); current_exe file!()\nconst TEXT:&str=r#\"trybuild:: file!() current_exe\"#;"),
            ("located","fn path() { std::env::current_exe(); }"),
            ("driver","fn compile() { trybuild :: TestCases::new(); }"),
            ("pinned","fn pinned() {}"),("scheduled","fn scheduled() {}"),("manual","fn manual() {}"),("declared","fn declared() {}"),
        ] {fs::write(root.join(format!("tests/{name}.rs")),source).unwrap();}
        fs::write(root.join(".config/nextest.toml"),"[[profile.default.overrides]]\nfilter='binary(scheduled)'\ntest-group='cargo-subprocess'\n[[profile.default.overrides]]\nfilter='binary(manual)'\nretries=2\n").unwrap();
        let packages=[("root","src/lib.rs"),("other","other/src/lib.rs")].into_iter().map(|(name,source)| {
            let directory=if name=="root" {root.clone()} else {root.join("other")};
            json!({"id":name,"name":name,"manifest_path":directory.join("Cargo.toml"),"features":{},"publish":null,
                "targets":[{"name":name,"src_path":root.join(source),"kind":["lib"]}]})
        }).collect::<Vec<_>>();
        let snapshot =
            json!({"workspace_root":root,"workspace_members":["root","other"],"packages":packages});
        let roster = from_metadata(&root, snapshot.clone()).unwrap();
        let rows = roster
            .standalone()
            .unwrap()
            .into_iter()
            .map(|row| (row.stem, row.reasons))
            .collect::<BTreeMap<_, _>>();
        assert!(rows["ordinary"].is_empty());
        assert!(rows["scheduled"].is_empty());
        for (name, reason) in [
            ("declared", "declared-test-target"),
            ("manual", "manual-nextest-binary"),
            ("driver", "trybuild-driver"),
            ("located", "location-sensitive"),
            ("pinned", "external-source-path"),
        ] {
            assert_eq!(rows[name], vec![reason.to_owned()], "{name}");
        }
        let mut missing = snapshot.clone();
        missing["workspace_members"] = json!(["root", "missing"]);
        assert!(from_metadata(&root, missing).is_err());
        let mut duplicate = snapshot.clone();
        duplicate["packages"]
            .as_array_mut()
            .unwrap()
            .push(snapshot["packages"][0].clone());
        assert!(from_metadata(&root, duplicate).is_err());
        fs::remove_file(root.join("other/src/lib.rs")).unwrap();
        assert!(roster.standalone().is_err());
        fs::remove_dir_all(root).unwrap();
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=source glob scopes are projections of enrolled inputs, and recursive ** accepts zero or many directories without crossing a single * segment
    #[test]
    fn recursive_glob_keeps_scope_boundaries() {
        let pattern = ":(glob)crates/openapp-*/src/**/*.rs";
        for path in [
            "crates/openapp-text/src/lib.rs",
            "crates/openapp-text/src/layout/table.rs",
        ] {
            assert!(crate::walk::glob_matches(pattern, path));
        }
        for path in [
            "crates/openapp-text/tests/test.rs",
            "examples/demo/src/main.rs",
            "crates/nested/openapp-text/src/lib.rs",
        ] {
            assert!(!crate::walk::glob_matches(pattern, path));
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the actual nextest serialization override equals the Cargo-target/module-graph generation, detecting stale handwritten names
    #[test]
    fn generated_cargo_subprocess_override_is_current() {
        let root = crate::walk::resolve_workspace_root();
        let roster = load(&root).unwrap();
        let expected = roster.cargo_subprocess_override().unwrap();
        let actual = fs::read_to_string(root.join(".config/nextest.toml")).unwrap();
        let start = actual.find("# BEGIN GENERATED cargo-subprocess").unwrap();
        let marker = "# END GENERATED cargo-subprocess\n";
        let end = start + actual[start..].find(marker).unwrap() + marker.len();
        assert_eq!(
            &actual[start..end],
            expected,
            "cargo-subprocess scheduling must be generated from the live Cargo target graph"
        );
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=only a spawning module no other source of its target calls narrows the serial group to its own tests
    #[test]
    fn only_a_private_module_beside_main_narrows_the_serial_group() {
        let root = std::env::temp_dir().join(format!("openapp-serial-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = |name: &str, text: &str| {
            let path = root.join(name);
            fs::write(&path, text).unwrap();
            path
        };
        let main = file("main.rs", "mod spawns; mod other;");
        let spawns = file("spawns.rs", "fn run() {}");
        let other = file("other.rs", "fn quiet() {}");
        let all = [main.clone(), spawns.clone(), other.clone()];
        let one = [spawns.clone()];
        assert_eq!(
            lone_spawning_module(&main, &one, &all).as_deref(),
            Some("spawns")
        );
        // Two spawning modules, a spawning root, and another kind of root.
        assert_eq!(
            lone_spawning_module(&main, &[spawns.clone(), other.clone()], &all),
            None
        );
        assert_eq!(
            lone_spawning_module(&main, std::slice::from_ref(&main), &all),
            None
        );
        assert_eq!(lone_spawning_module(&other, &one, &all), None);
        // A caller elsewhere in the target starts Cargo too.
        file("other.rs", "fn loud() { crate::spawns::run() }");
        assert_eq!(lone_spawning_module(&main, &one, &all), None);
        fs::remove_dir_all(root).unwrap();
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=only real Cargo and trybuild constructors enroll a source; escaped/raw string fixtures and comments cannot forge a scheduling member
    #[test]
    fn cargo_constructor_detection_uses_rust_expressions() {
        for source in ["fn real() { std::process::Command::new(\"cargo\").args([\"build\"]); }",
                       "fn real() { let cargo=std::env::var_os(\"CARGO\").unwrap_or_else(|| \"cargo\".into()); Command::new(cargo); }",
                       "fn real() { Command::new(env!(\"CARGO\")); }",
                       "fn real() { trybuild::TestCases::new(); }"] {assert!(cargo_subprocess_source(source).unwrap(),"{source}");}
        for source in [
            "// Command::new(\"cargo\")\nfn ordinary() {}",
            "const FIXTURE:&str=r#\"Command::new(\"cargo\"); trybuild::TestCases::new();\"#;",
            "fn ordinary() { Command::new(\"git\"); }",
        ] {
            assert!(!cargo_subprocess_source(source).unwrap(), "{source}");
        }
    }
}
