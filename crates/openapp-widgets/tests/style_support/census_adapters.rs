//! Population contract shared by typed suite adapters. The fixture metadata T
//! stays suite-specific; identity and observation accounting do not.
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Identity {
    pub(crate) production: &'static str,
    pub(crate) mounted: &'static str,
}

pub(crate) struct Adapter<T> {
    pub(crate) identity: Identity,
    pub(crate) variant: &'static str,
    pub(crate) fixture: T,
}

pub(crate) struct Observations {
    expected: BTreeSet<(Identity, &'static str)>,
    observed: BTreeSet<(Identity, &'static str)>,
    errors: Vec<String>,
}

impl Observations {
    pub(crate) fn new<T>(cases: &[Adapter<T>]) -> Self {
        let expected: BTreeSet<_> = cases.iter().map(|c| (c.identity, c.variant)).collect();
        let mut errors = Vec::new();
        if expected.is_empty() {
            errors.push("suite population is empty".into());
        }
        if expected.len() != cases.len() {
            errors.push("duplicate identity/variant in suite population".into());
        }
        Self {
            expected,
            observed: BTreeSet::new(),
            errors,
        }
    }
    /// Called after the probe returns its real observation, including failures;
    /// merely mounting or retrieving the fixture is not an observation.
    pub(crate) fn record<T>(&mut self, case: &Adapter<T>, findings: Vec<String>) {
        let key = (case.identity, case.variant);
        if !self.expected.contains(&key) {
            self.errors
                .push(format!("unexpected observed case: {key:?}"));
        }
        if !self.observed.insert(key) {
            self.errors.push(format!("duplicate observation: {key:?}"));
        }
        self.errors.extend(
            findings.into_iter().map(|finding| {
                format!("{} [{}]: {finding}", case.identity.production, case.variant)
            }),
        );
    }
    pub(crate) fn finish(mut self) -> Vec<String> {
        self.errors.extend(
            self.expected
                .difference(&self.observed)
                .map(|key| format!("unobserved case: {key:?}")),
        );
        self.errors
    }
}

/// Construct all required adapters or return the named missing fixtures. No
/// successful subset can escape from a partially populated census.
pub(crate) fn require_all<T>(
    rows: impl IntoIterator<Item = (Identity, &'static str, Result<T, String>)>,
) -> Result<Vec<Adapter<T>>, Vec<String>> {
    let mut adapters = Vec::new();
    let mut errors = Vec::new();
    for (identity, variant, fixture) in rows {
        match fixture {
            Ok(fixture) => adapters.push(Adapter {
                identity,
                variant,
                fixture,
            }),
            Err(reason) => errors.push(format!(
                "{} [{variant}]: missing fixture: {reason}",
                identity.production
            )),
        }
    }
    if adapters.is_empty() && errors.is_empty() {
        errors.push("census is empty".into());
    }
    if errors.is_empty() {
        Ok(adapters)
    } else {
        Err(errors)
    }
}
