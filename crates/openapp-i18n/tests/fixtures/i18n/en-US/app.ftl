# C3 trybuild fixture catalog — the source-language (en-US) bundle the `tr!` macro
# parses at macro-expansion time for compile-time key/arg validation (DECISIONS.md Q6).
#
# This is a REAL on-disk .ftl that the trybuild fixtures resolve against via
# OPENAPP_I18N_DIR=tests/fixtures/i18n (set by the ui_tr.rs driver). The macro walks
# i18n/en-US/*.ftl, collects message ids + each message's `{ $var }` reference set, and
# validates the call site against them.
#
# `welcome` references exactly one variable, `{ $name }`. The pass fixture calls
# tr!("welcome", name = ...) (arg set matches); the arg-mismatch compile_fail fixture
# calls it with the wrong arg set (must fail with the DD-C3-1 span-pointed diagnostic).
# There is deliberately NO `welcome-misspelled` key — the unknown-key compile_fail fixture
# references it to force the unknown-key diagnostic.
save-button = Save
welcome = Welcome, { $name }!
# A plural-bearing message: the `{ $count -> [one] … *[other] … }` CLDR plural
# select classifies `$count` NUMERIC (its selector is a plural-shaped Select), so
# the `tr!` macro emits `set_number` for it — routing the count through
# fluent-bundle's CLDR plural category matcher. This is the DD-C3-2 numeric slice.
items-count = { $count ->
    [one] one item
   *[other] { $count } items
}
