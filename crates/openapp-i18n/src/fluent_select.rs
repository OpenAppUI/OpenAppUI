//! **One plural source and one number printer for Fluent**.
//!
//! `fluent-bundle` selects a `{ $n -> [one] … *[other] … }` variant through its
//! own, older plural rules (no CLDR `many` for fr, es or it) and prints numbers
//! raw. This module makes the translator use `openapp_i18n`'s rules for both,
//! with no catalog edit:
//!
//! - **Selects, rewritten at load** ([`rewrite_plural_selects`], the ONE rewrite
//!   every catalog goes through — compiled-in, on disk, and a watched
//!   directory's reload). A select over a variable whose keys are plural
//!   categories and/or numbers gets its selector wrapped in the registered
//!   function `OPENAPP_PLURAL`, which answers the category of the BUNDLE's
//!   language ([`plural_category`]) as a string — the grammar is the message's.
//!   A number key is an exact match and wins wherever it stands: `[1]` is
//!   renamed `[openapp-exact-0]`, and the function answers that name when the
//!   number equals the key. A select over a string variable keeps matching by
//!   the string (the function passes a non-number through unchanged); a select
//!   whose keys are neither categories nor numbers is not touched at all.
//! - **Numbers, printed through [`format::number`]** in the ACTIVE locale: the
//!   bundle's formatter hook reads the locale the translator scoped around the
//!   resolve ([`with_number_locale`]). So one message can carry French grammar
//!   and Swiss digits.
//!
//! The rewrite is a byte splice: everything outside a rewritten selector and
//! its number keys is the author's text, byte for byte, and a source that does
//! not parse is left as it is, so its errors are the parser's own.
//!
//! [`format::number`]: crate::format::number
//! [`plural_category`]: crate::format::number::plural_category

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;

use fluent::types::FluentNumberStyle;
use fluent::{FluentBundle, FluentResource, FluentValue};
use fluent_syntax::ast;
use unic_langid::LanguageIdentifier;

use openapp_geo::Locale;

use crate::format::number::{format, plural_category, NumberOptions, PluralCategory};

/// The registered selector function the rewrite wraps plural selects in.
const PLURAL_FN: &str = "OPENAPP_PLURAL";
/// The key an exact number key is renamed to, by its index among the select's
/// number keys.
const EXACT_KEY: &str = "openapp-exact-";
/// The CLDR plural category names.
const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// One replacement in the source: `range` becomes `text`.
struct Splice {
    range: Range<usize>,
    text: String,
}

/// Rewrite every plural select of a Fluent `source` onto `OPENAPP_PLURAL` (see
/// the module doc). Returns the source unchanged (borrowed) when it has no such
/// select or does not parse.
pub(crate) fn rewrite_plural_selects(source: &str) -> Cow<'_, str> {
    let Ok(resource) = fluent_syntax::parser::parse(source) else {
        return Cow::Borrowed(source);
    };
    let mut splices = Vec::new();
    for entry in &resource.body {
        let (value, attributes) = match entry {
            ast::Entry::Message(message) => (message.value.as_ref(), &message.attributes),
            ast::Entry::Term(term) => (Some(&term.value), &term.attributes),
            _ => continue,
        };
        for pattern in value.into_iter().chain(attributes.iter().map(|a| &a.value)) {
            rewrite_pattern(source, pattern, &mut splices);
        }
    }
    if splices.is_empty() {
        return Cow::Borrowed(source);
    }
    splices.sort_by_key(|s| s.range.start);
    let mut out = String::with_capacity(source.len() + 32 * splices.len());
    let mut at = 0;
    for splice in splices {
        out.push_str(&source[at..splice.range.start]);
        out.push_str(&splice.text);
        at = splice.range.end;
    }
    out.push_str(&source[at..]);
    Cow::Owned(out)
}

/// The byte range of `slice` inside `source`, when it is a subslice of it (the
/// parser's `&str` AST borrows every name and literal from its input).
fn range_in(source: &str, slice: &str) -> Option<Range<usize>> {
    let start = (slice.as_ptr() as usize).checked_sub(source.as_ptr() as usize)?;
    let end = start + slice.len();
    (end <= source.len() && source.get(start..end) == Some(slice)).then_some(start..end)
}

fn rewrite_pattern(source: &str, pattern: &ast::Pattern<&str>, out: &mut Vec<Splice>) {
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            rewrite_expression(source, expression, out);
        }
    }
}

fn rewrite_expression(source: &str, expression: &ast::Expression<&str>, out: &mut Vec<Splice>) {
    match expression {
        ast::Expression::Select { selector, variants } => {
            for variant in variants {
                rewrite_pattern(source, &variant.value, out);
            }
            rewrite_select(source, selector, variants, out);
        }
        ast::Expression::Inline(ast::InlineExpression::Placeable { expression }) => {
            rewrite_expression(source, expression, out);
        }
        ast::Expression::Inline(_) => {}
    }
}

fn rewrite_select(
    source: &str,
    selector: &ast::InlineExpression<&str>,
    variants: &[ast::Variant<&str>],
    out: &mut Vec<Splice>,
) {
    let ast::InlineExpression::VariableReference { id } = selector else {
        return;
    };
    let mut numbers = Vec::new();
    let mut only_categories = true;
    for variant in variants {
        match &variant.key {
            ast::VariantKey::NumberLiteral { value } => numbers.push(*value),
            ast::VariantKey::Identifier { name } => only_categories &= CATEGORIES.contains(name),
        }
    }
    if numbers.is_empty() && !only_categories {
        // A select over a string (`[male]`, `[female]`, …): not a plural.
        return;
    }
    let Some(name) = range_in(source, id.name) else {
        return;
    };
    // `$name` — the `$` is the byte before the identifier.
    if name.start == 0 || source.as_bytes()[name.start - 1] != b'$' {
        return;
    }
    let mut keys = Vec::new();
    for variant in variants {
        if let ast::VariantKey::NumberLiteral { value } = &variant.key {
            match range_in(source, value) {
                Some(range) => keys.push(range),
                None => return,
            }
        }
    }
    let mut call = format!("{PLURAL_FN}(${}", id.name);
    for number in &numbers {
        call.push_str(", ");
        call.push_str(number);
    }
    call.push(')');
    out.push(Splice {
        range: name.start - 1..name.end,
        text: call,
    });
    for (index, range) in keys.into_iter().enumerate() {
        out.push(Splice {
            range,
            text: format!("{EXACT_KEY}{index}"),
        });
    }
}

/// Parse a catalog source through the one rewrite. The parse errors are the raw
/// source's own (a source that does not parse is not rewritten).
pub(crate) fn resource(
    source: &str,
) -> Result<FluentResource, (FluentResource, Vec<fluent_syntax::parser::ParserError>)> {
    FluentResource::try_new(rewrite_plural_selects(source).into_owned())
}

/// A bundle for `langid`: `OPENAPP_PLURAL` answers the categories of ITS
/// language, and numbers print through `format::number` in the active locale.
/// FSI/PDI placeable isolation is the `fluent` default and is kept.
pub(crate) fn bundle(langid: &LanguageIdentifier) -> FluentBundle<FluentResource> {
    let mut bundle: FluentBundle<FluentResource> = FluentBundle::new(vec![langid.clone()]);
    let grammar = Locale::from_bcp47(&langid.to_string());
    bundle
        .add_function(PLURAL_FN, move |positional, _named| {
            plural_selector(positional, &grammar)
        })
        .expect("a fresh bundle has no functions");
    bundle
        .add_function("NUMBER", number_function)
        .expect("NUMBER is registered once");
    bundle.set_formatter(Some(print_number));
    bundle
}

/// Fluent's `NUMBER($n)`: the number itself, which the bundle's
/// formatter prints through the one number formatter in the format locale (its
/// digits and grouping). `NUMBER` marks an argument numeric for `tr!` (the
/// macro classifies it so); without this function a catalog's `NUMBER(...)`
/// printed `{NUMBER()}`. Its options (`minimumFractionDigits`, `style`, …) are
/// not supported: a call with a named option — or with a non-number — is an
/// error value, never a silently ignored option.
fn number_function<'a>(
    positional: &[FluentValue<'a>],
    named: &fluent::FluentArgs,
) -> FluentValue<'a> {
    if named.iter().next().is_some() {
        return FluentValue::Error;
    }
    match positional {
        [value @ FluentValue::Number(_)] => value.clone(),
        _ => FluentValue::Error,
    }
}

/// `OPENAPP_PLURAL($n, k0, k1, …)`: the exact key `openapp-exact-i` when `$n`
/// equals the i-th number key, else `$n`'s plural category in `grammar`; a
/// non-number passes through unchanged (a string selector matches by string).
fn plural_selector<'a>(positional: &[FluentValue<'a>], grammar: &Locale) -> FluentValue<'a> {
    let Some(value) = positional.first() else {
        return FluentValue::None;
    };
    let FluentValue::Number(number) = value else {
        return value.clone();
    };
    for (index, key) in positional[1..].iter().enumerate() {
        if matches!(key, FluentValue::Number(key) if key.value == number.value) {
            return FluentValue::from(format!("{EXACT_KEY}{index}"));
        }
    }
    FluentValue::from(category_name(plural_category(number.value, grammar)))
}

fn category_name(category: PluralCategory) -> &'static str {
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

thread_local! {
    /// The locale numbers print in while the translator resolves a message.
    static NUMBER_LOCALE: RefCell<Option<Locale>> = const { RefCell::new(None) };
}

/// Run `resolve` with numbers printing in the FORMAT locale (the
/// user's region with the strings language; `fallback` — the translator's head
/// catalog — when no locale service is installed); the previous scope is
/// restored after it — on a panic too (a drop guard), so an unwind out of
/// `resolve` never leaves the thread's scope set.
pub(crate) fn with_format_locale<R>(fallback: Option<Locale>, resolve: impl FnOnce() -> R) -> R {
    // A tracking read (card `w5-120a`): a message resolved inside a reactive
    // scope follows the format locale — a region change re-runs the scope, as
    // the strings locale does in `FluentTranslator::active_head_locale`.
    let locale = crate::format_locale_signal()
        .map(|format| format.get())
        .or(fallback)
        .unwrap_or(Locale::EN_US);
    with_number_locale(locale, resolve)
}

/// [`with_format_locale`] with an explicit locale.
fn with_number_locale<R>(locale: Locale, resolve: impl FnOnce() -> R) -> R {
    struct Restore(Option<Locale>);
    impl Drop for Restore {
        #[cfg_attr(debug_assertions, inline(never))]
        fn drop(&mut self) {
            let previous = self.0.take();
            // `try_with`: during thread teardown the slot may be gone, and a
            // panic in a destructor there is a fatal abort (G79).
            let _ = NUMBER_LOCALE.try_with(|cell| *cell.borrow_mut() = previous);
        }
    }
    // The thread-local is named only in non-generic fns (tests/misc_12/conf_tls_outside_hot_patches.rs).
    #[cfg_attr(debug_assertions, inline(never))]
    fn swap_in(locale: Locale) -> Option<Locale> {
        NUMBER_LOCALE.with(|cell| cell.replace(Some(locale)))
    }
    let _restore = Restore(swap_in(locale));
    resolve()
}

/// The bundle's formatter hook: a decimal number prints through
/// `format::number` in the scoped locale, its fraction digits and grouping as
/// the message asked; anything else keeps Fluent's own printing.
/// The locale [`with_number_locale`] scoped, read outside the generic
/// [`print_number`] (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn number_locale() -> Option<Locale> {
    NUMBER_LOCALE.with(|cell| cell.borrow().clone())
}

fn print_number<M>(value: &FluentValue, _intls: &M) -> Option<String> {
    let FluentValue::Number(number) = value else {
        return None;
    };
    let options = &number.options;
    if options.style != FluentNumberStyle::Decimal
        || options.minimum_integer_digits.is_some()
        || options.minimum_significant_digits.is_some()
        || options.maximum_significant_digits.is_some()
    {
        return None;
    }
    let locale = number_locale()?;
    let defaults = NumberOptions::default();
    let digits =
        |d: Option<usize>, default: u8| d.map_or(default, |d| u8::try_from(d).unwrap_or(u8::MAX));
    let min_fraction_digits = digits(
        options.minimum_fraction_digits,
        defaults.min_fraction_digits,
    );
    let max_fraction_digits = digits(
        options.maximum_fraction_digits,
        defaults.max_fraction_digits,
    )
    .max(min_fraction_digits);
    Some(format(
        number.value,
        &locale,
        NumberOptions {
            min_fraction_digits,
            max_fraction_digits,
            grouping: options.use_grouping,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::rewrite_plural_selects;

    /// A resolve that panics (a custom function, an unwind a harness catches)
    /// leaves the thread's number scope as it was.
    #[test]
    fn a_panicking_resolve_leaves_the_number_scope_as_it_was() {
        use super::{with_number_locale, NUMBER_LOCALE};
        use openapp_geo::Locale;
        let scope = || NUMBER_LOCALE.with(|cell| cell.borrow().clone());
        assert_eq!(scope(), None);
        let caught = std::panic::catch_unwind(|| {
            with_number_locale(Locale::from_bcp47("de-CH"), || panic!("a resolve panics"))
        });
        assert!(caught.is_err());
        assert_eq!(scope(), None, "the panic left the scope set");
        with_number_locale(Locale::from_bcp47("fr"), || {
            let caught = std::panic::catch_unwind(|| {
                with_number_locale(Locale::from_bcp47("de"), || panic!("nested"))
            });
            assert!(caught.is_err());
            assert_eq!(
                scope(),
                Some(Locale::from_bcp47("fr")),
                "a nested panic did not restore the outer scope"
            );
        });
        assert_eq!(scope(), None);
    }

    /// `NUMBER($n)` prints what a numeric `{ $n }` prints — the
    /// one number formatter in the scope's locale — and a named option is an
    /// error, never silently ignored.
    #[test]
    fn number_prints_through_the_one_formatter_and_refuses_options() {
        use super::{bundle, resource, with_number_locale};
        use openapp_geo::Locale;
        let langid: unic_langid::LanguageIdentifier = "de".parse().expect("de");
        let mut b = bundle(&langid);
        b.add_resource(
            resource("plain = { $n }\nwrapped = { NUMBER($n) }\noption = { NUMBER($n, minimumFractionDigits: 2) }\n")
                .expect("parses"),
        )
        .expect("no overlap");
        let mut args = fluent::FluentArgs::new();
        args.set("n", 1234567);
        let format = |id: &str| {
            let mut errors = Vec::new();
            let pattern = b.get_message(id).and_then(|m| m.value()).expect("message");
            let out = with_number_locale(Locale::from_bcp47("de-CH"), || {
                b.format_pattern(pattern, Some(&args), &mut errors)
                    .into_owned()
            });
            (out.replace(['\u{2068}', '\u{2069}'], ""), errors.len())
        };
        let (plain, _) = format("plain");
        let (wrapped, wrapped_errors) = format("wrapped");
        assert_eq!(wrapped, plain, "NUMBER($n) prints what {{ $n }} prints");
        assert_eq!(wrapped_errors, 0, "NUMBER($n) resolves without an error");
        assert_ne!(
            wrapped, "1234567",
            "the number went through the formatter (grouped)"
        );
        let (option, _) = format("option");
        assert_ne!(
            option, plain,
            "a named option is refused, not silently ignored: {option:?}"
        );
    }

    /// The rewrite of a plural select touches its selector and nothing else.
    #[test]
    fn a_plural_select_gets_the_plural_selector() {
        let src = "items = { $count ->\n    [one] one item\n   *[other] { $count } items\n}\n";
        let want = "items = { OPENAPP_PLURAL($count) ->\n    [one] one item\n   *[other] { $count } items\n}\n";
        assert_eq!(rewrite_plural_selects(src), want);
    }

    /// Number keys are passed to the selector and renamed by their index, the
    /// categories stay; a select nested in a variant is rewritten too.
    #[test]
    fn number_keys_become_exact_keys_and_nested_selects_are_rewritten() {
        let src = "n = { $n ->\n    [one] { $m ->\n        [0] none\n       *[other] some\n    }\n    [1] exactly\n   *[other] more\n}\n";
        let want = "n = { OPENAPP_PLURAL($n, 1) ->\n    [one] { OPENAPP_PLURAL($m, 0) ->\n        [openapp-exact-0] none\n       *[other] some\n    }\n    [openapp-exact-0] exactly\n   *[other] more\n}\n";
        assert_eq!(rewrite_plural_selects(src), want);
    }

    /// A select over a string is not touched; neither is a source without a
    /// select, nor one that does not parse — they come back borrowed, byte for byte.
    #[test]
    fn what_is_not_a_plural_select_is_left_byte_for_byte() {
        for src in [
            "who = { $g ->\n    [male] he\n   *[other] they\n}\n",
            "# A comment.\n-brand = Open\n    .gender = neuter\nsave = Save { -brand }\n    .title = { -brand } saves\n",
            "broken = { $n ->\n    [one] x\n",
        ] {
            let out = rewrite_plural_selects(src);
            assert!(matches!(out, std::borrow::Cow::Borrowed(_)), "{src:?} was rewritten to {out:?}");
        }
    }

    /// A message with a comment, a term reference and an attribute survives byte
    /// for byte beside a rewritten select: only the selector changes.
    #[test]
    fn untouched_messages_survive_beside_a_rewritten_select() {
        let head = "# The brand, never translated.\n-brand = Open\n    .gender = neuter\n## Buttons\nsave = Save { -brand }\n    .title = { -brand } saves your work\n";
        let src =
            format!("{head}items = {{ $count ->\n    [one] one\n   *[other] {{ $count }}\n}}\n");
        let out = rewrite_plural_selects(&src);
        assert!(out.starts_with(head), "the untouched head changed: {out:?}");
        assert_eq!(out.replacen("OPENAPP_PLURAL($count)", "$count", 1), src);
    }
}
