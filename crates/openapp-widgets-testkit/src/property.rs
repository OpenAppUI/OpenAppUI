//! One property runner policy, shared as source by the lower signals tests.
//! This file depends only on std and proptest; signals gain no GUI dependency.
use proptest::test_runner::{FailurePersistence, PersistedSeed};
use proptest::{
    strategy::Strategy,
    test_runner::{Config, TestCaseResult, TestError, TestRng, TestRunner},
};
use std::path::{Path, PathBuf};

/// Property execution with unchanged caller budgets and RNG selection.
pub struct PropertyRunner {
    runner: TestRunner,
    regression: PathBuf,
}
impl PropertyRunner {
    /// The one runner installation; an explicit RNG preserves a fixed corpus.
    pub fn new(mut config: Config, rng: Option<TestRng>, regression: PathBuf) -> Self {
        // Callers may preserve their RNG and budgets, but never opt out of regressions.
        config.failure_persistence = Some(Box::new(Persistence(regression.clone())));
        let runner = match rng {
            Some(rng) => TestRunner::new_with_rng(config, rng),
            None => TestRunner::new(config),
        };
        Self { runner, regression }
    }
    /// Run and shrink using Proptest's existing algorithm.
    pub fn run<S: Strategy>(
        &mut self,
        strategy: &S,
        test: impl Fn(S::Value) -> TestCaseResult,
    ) -> Result<(), TestError<S::Value>> {
        let result = self.runner.run(strategy, test);
        if let Err(error) = &result {
            eprintln!("property failure {}: {error:?}", self.regression.display());
        }
        result
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Persistence(PathBuf);
// One process lock protects concurrent property tests sharing a regression file.
static PERSISTENCE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
impl FailurePersistence for Persistence {
    fn load_persisted_failures2(&self, _: Option<&'static str>) -> Vec<PersistedSeed> {
        let _lock = PERSISTENCE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let text = match std::fs::read_to_string(&self.0) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => panic!(
                "cannot read property regressions {}: {error}",
                self.0.display()
            ),
        };
        text.lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .map(|line| {
                let encoded = line.split(" # shrunk = ").next().unwrap();
                encoded.parse().unwrap_or_else(|_| {
                    panic!(
                        "invalid property regression seed in {}: {encoded}",
                        self.0.display()
                    )
                })
            })
            .collect()
    }
    fn save_persisted_failure2(
        &mut self,
        _: Option<&'static str>,
        seed: PersistedSeed,
        shrunk: &dyn std::fmt::Debug,
    ) {
        use std::io::Write;
        let encoded = seed.to_string();
        let shrunk = format!("{shrunk:?}").replace('\n', "\\n");
        eprintln!("property regression {}: seed = {encoded}; shrunk = {shrunk}; add this shrunk case as a deterministic leg today", self.0.display());
        let _lock = PERSISTENCE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let previous = match std::fs::read_to_string(&self.0) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => panic!(
                "cannot read property regressions {}: {error}",
                self.0.display()
            ),
        };
        if previous
            .lines()
            .any(|line| line.split(" # shrunk = ").next() == Some(encoded.as_str()))
        {
            return;
        }
        if let Some(parent) = self.0.parent() {
            std::fs::create_dir_all(parent).expect("create property regression directory");
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
            .expect("open property regression file");
        writeln!(file, "{encoded} # shrunk = {shrunk}")
            .expect("persist property failure seed and shrunk case");
        file.sync_data()
            .expect("flush property regression before reporting failure");
    }
    fn box_clone(&self) -> Box<dyn FailurePersistence> {
        Box::new(self.clone())
    }
    fn eq(&self, other: &dyn FailurePersistence) -> bool {
        other.as_any().downcast_ref::<Self>() == Some(self)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
/// Stable function identity keeps regression files independent of source-line moves.
pub fn regression_path(manifest: &str, identity: &str) -> PathBuf {
    let name = identity
        .trim_end_matches("::__property_identity")
        .replace("::", "/");
    Path::new(manifest)
        .join("proptest-regressions")
        .join(name)
        .with_extension("txt")
}
/// Install one property runner at the caller's stable test/function identity.
#[macro_export]
macro_rules! property_runner {
    ($config:expr $(,)?) => {
        $crate::property_runner!($config, None)
    };
    ($config:expr, $rng:expr $(,)?) => {{
        fn __property_identity() {}
        let identity = std::any::type_name_of_val(&__property_identity);
        $crate::property::PropertyRunner::new(
            $config,
            $rng,
            $crate::property::regression_path(env!("CARGO_MANIFEST_DIR"), identity),
        )
    }};
}
