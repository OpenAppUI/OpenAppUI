//! **anti-vapor feature-coverage seam — `spellcheck` positive outcome.**
//!
//! The `spellcheck` feature activates the NSSpellChecker-backed provider
//! (`dep:objc2-app-kit` et al). This seam pins the POSITIVE path — the
//! REAL system checker flags a misspelling and yields Some suggestion —
//! named to the `seam_<feature>_*` convention the anti-vapor scanner
//! matches. The worker/bridge behavior is covered by the
//! `p6_08_spellcheck_*` suite with a deterministic fake provider; THIS
//! seam exercises the production provider itself (macOS only).

use openapp_geo::Locale;
use openapp_text::spellcheck::{SpellCheckProvider, SystemSpellCheckerProvider, WordVerdict};

#[test]
fn seam_spellcheck_system_checker_flags_misspelling_with_some_suggestion() {
    let provider = SystemSpellCheckerProvider::shared()
        .expect("macOS + spellcheck: the system checker is available");
    let locale = Locale::EN_US;

    assert!(
        provider.supports_locale(&locale),
        "the system checker must support en-US"
    );
    assert_eq!(
        provider.check_word("hello", &locale),
        WordVerdict::Correct,
        "a correctly-spelled word must verdict Correct"
    );
    // NOTE: 'teh' reads Correct on machines whose autocorrect dictionary
    // learned it — use the classic 'recieve' (flagged by the stock
    // dictionary, canonical suggestion 'receive').
    assert_eq!(
        provider.check_word("recieve", &locale),
        WordVerdict::MisSpelled,
        "the classic misspelling 'recieve' must verdict MisSpelled"
    );

    let sugs = provider.suggestions("recieve", &locale, 5);
    // SHAPE IS LOAD-BEARING — keep this an `Option`-shaped assertion.
    //
    // Two gates read this line and they pull in opposite directions:
    //
    //   * `cargo xtask audit-anti-vapor`'s feature-flag-coverage detector
    //     accepts a `seam_<feature>_*` file only when it asserts an `Ok(_)` /
    //     `Some(_)`-shaped OUTCOME. An emptiness check is invisible to it, so
    //     the `spellcheck` feature reads as "no positive-outcome test" and the
    //     whole audit-all chain goes RED.
    //   * clippy denies both `matches!(x.first(), Some(_))`
    //     (`redundant_pattern_matching`) and `x.first().is_some()`
    //     (`unnecessary_first_then_check`) as roundabout emptiness checks.
    //
    // The first attempt at satisfying clippy alone (61da1968c rewrote this to
    // `!sugs.is_empty()`) silently deleted the coverage signal along with the
    // lint. A guarded `matches!` satisfies both readers — and is not a dressed-up
    // emptiness check at all: it asserts the first suggestion is a NON-EMPTY
    // string, which is what "yields a usable correction" actually means.
    assert!(
        matches!(sugs.first(), Some(s) if !s.is_empty()),
        "the system checker must yield Some non-empty suggestion for 'recieve'; got {sugs:?}"
    );
}
