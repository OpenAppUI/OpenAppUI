//! Private reader for this crate's ruled callback schema, not a Rust macro
//! expander. It follows the live invocation, sole-rule emitter and table;
//! unrecognized shapes fail closed. Literal tokens cannot impersonate code.
use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use syn::{
    parse::{Parse, ParseStream},
    Attribute, Ident, Token, Type,
};

fn err(message: impl Into<String>) -> String {
    message.into()
}
fn atoms(stream: TokenStream) -> Vec<String> {
    fn walk(stream: TokenStream, out: &mut Vec<String>) {
        for token in stream {
            match token {
                TokenTree::Group(g) => {
                    out.push(format!("open:{:?}", g.delimiter()));
                    walk(g.stream(), out);
                    out.push("close".into());
                }
                TokenTree::Ident(i) => out.push(format!("ident:{i}")),
                TokenTree::Punct(p) => out.push(format!("punct:{}", p.as_char())),
                TokenTree::Literal(l) => out.push(format!("literal:{l}")),
            }
        }
    }
    let mut out = Vec::new();
    walk(stream, &mut out);
    out
}
fn same(actual: TokenStream, expected: &str) -> bool {
    atoms(actual) == atoms(expected.parse().expect("valid reader control tokens"))
}
fn rule(source: &str, name: &str) -> Result<(TokenStream, TokenStream), String> {
    let file = syn::parse_file(source).map_err(|e| e.to_string())?;
    let found: Vec<_> = file
        .items
        .into_iter()
        .filter_map(|item| match item {
            syn::Item::Macro(m)
                if m.ident.as_ref().is_some_and(|n| n == name)
                    && m.mac.path.is_ident("macro_rules") =>
            {
                Some(m)
            }
            _ => None,
        })
        .collect();
    if found.len() != 1 {
        return Err(err(format!("one real macro_rules! {name} required")));
    }
    if found[0]
        .attrs
        .iter()
        .any(|a| a.path().is_ident("macro_export"))
    {
        return Err(err(format!("{name} must stay a private callback macro")));
    }
    let parts: Vec<_> = found[0].mac.tokens.clone().into_iter().collect();
    match parts.as_slice() {
        [TokenTree::Group(input), TokenTree::Punct(eq), TokenTree::Punct(gt), TokenTree::Group(output), rest @ ..]
            if eq.as_char() == '='
                && gt.as_char() == '>'
                && (rest.is_empty()
                    || matches!(rest, [TokenTree::Punct(p)] if p.as_char() == ';')) =>
        {
            Ok((input.stream(), output.stream()))
        }
        _ => Err(err(format!(
            "{name}: expected one matcher and one expansion"
        ))),
    }
}
fn schema_path(path: &syn::Path) -> bool {
    path.segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        == ["crate", "style_fields", "with_style_fields"]
}
fn callback(tokens: TokenStream) -> Result<(String, TokenStream), String> {
    let mut tokens = tokens.into_iter();
    match (tokens.next(), tokens.next()) {
        (Some(TokenTree::Ident(name)), Some(TokenTree::Punct(p))) if p.as_char() == ';' => {
            Ok((name.to_string(), tokens.collect()))
        }
        _ => Err(err("schema invocation must name a callback followed by ;")),
    }
}
fn normalize_crate(stream: TokenStream) -> TokenStream {
    let mut out = TokenStream::new();
    let mut tokens = stream.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Punct(ref p)
                if p.as_char() == '$'
                    && matches!(tokens.peek(), Some(TokenTree::Ident(i)) if i == "crate") =>
            {
                out.extend([tokens.next().expect("peeked crate")]);
            }
            TokenTree::Group(g) => out.extend([TokenTree::Group(Group::new(
                g.delimiter(),
                normalize_crate(g.stream()),
            ))]),
            token => out.extend([token]),
        }
    }
    out
}
fn word(input: ParseStream<'_>, want: &str) -> syn::Result<()> {
    let got: Ident = input.parse()?;
    if got == want {
        Ok(())
    } else {
        Err(syn::Error::new(got.span(), format!("expected {want}")))
    }
}
fn docs(input: ParseStream<'_>) -> syn::Result<String> {
    let content;
    syn::bracketed!(content in input);
    let attrs = content.call(Attribute::parse_outer)?;
    if !content.is_empty() {
        return Err(content.error("only real doc attributes belong in a docs group"));
    }
    let mut out = Vec::new();
    for attr in attrs {
        match attr.meta {
            syn::Meta::NameValue(v) if v.path.is_ident("doc") => match v.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => out.push(s.value()),
                _ => return Err(content.error("doc value must be a string")),
            },
            _ => return Err(content.error("expected doc attribute")),
        }
    }
    if out.is_empty() {
        return Err(content.error("field documentation missing"));
    }
    Ok(out.join("\n"))
}
fn type_text(ty: &Type) -> Result<String, String> {
    let Type::Path(p) = ty else {
        return Err(err("unsupported field type; repoint reader explicitly"));
    };
    if p.qself.is_some() {
        return Err(err("qualified-self field type unsupported"));
    }
    let segment = p
        .path
        .segments
        .last()
        .ok_or_else(|| err("empty type path"))?;
    let mut out = segment.ident.to_string();
    match &segment.arguments {
        syn::PathArguments::None => {}
        syn::PathArguments::AngleBracketed(args) => {
            let mut items = Vec::new();
            for arg in &args.args {
                match arg {
                    syn::GenericArgument::Type(t) => items.push(type_text(t)?),
                    _ => return Err(err("non-type generic field argument")),
                }
            }
            out.push('<');
            out.push_str(&items.join(","));
            out.push('>');
        }
        _ => return Err(err("parenthesized field arguments unsupported")),
    }
    Ok(out)
}
struct Row {
    name: String,
    ty: Type,
    style_docs: String,
    props_docs: String,
}
impl Parse for Row {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let name: Ident = input.parse()?;
        input.parse::<Token![:]>()?;
        let ty = input.parse()?;
        input.parse::<Token![=>]>()?;
        let _: Type = input.parse()?;
        input.parse::<Token![;]>()?;
        word(input, "tag")?;
        let _: Ident = input.parse()?;
        input.parse::<Token![;]>()?;
        word(input, "cascade")?;
        let policy;
        syn::bracketed!(policy in input);
        let kind: Ident = policy.parse()?;
        if kind == "reset" {
            let _: syn::Expr = policy.parse()?;
        } else if kind != "inherit" {
            return Err(policy.error("unknown cascade policy"));
        }
        if !policy.is_empty() {
            return Err(policy.error("extra cascade tokens"));
        }
        input.parse::<Token![;]>()?;
        for (label, allowed) in [
            (
                "resolve",
                &["copy", "clone", "font_size", "padding", "radius"][..],
            ),
            ("read", &["any", "valid_font_size", "finite"][..]),
            ("painted", &["widget", "runtime"][..]),
        ] {
            word(input, label)?;
            let value: Ident = input.parse()?;
            if !allowed.contains(&value.to_string().as_str()) {
                return Err(syn::Error::new(value.span(), "unknown field policy"));
            }
            input.parse::<Token![;]>()?;
        }
        word(input, "style_docs")?;
        let style_docs = docs(input)?;
        input.parse::<Token![;]>()?;
        word(input, "props_docs")?;
        let props_docs = docs(input)?;
        Ok(Self {
            name: name.to_string(),
            ty,
            style_docs,
            props_docs,
        })
    }
}
fn sections(schema: &str) -> Result<(Vec<Row>, TokenStream), String> {
    let (input, output) = rule(schema, "with_style_fields")?;
    if !same(input, "$callback:ident; $($context:tt)*") {
        return Err(err("schema callback matcher changed"));
    }
    let parts: Vec<_> = output.into_iter().collect();
    let body = match parts.as_slice() {
        [TokenTree::Punct(dollar), TokenTree::Ident(name), TokenTree::Punct(bang), TokenTree::Group(g)]
            if dollar.as_char() == '$'
                && name == "callback"
                && bang.as_char() == '!'
                && g.delimiter() == Delimiter::Brace =>
        {
            g.stream()
        }
        _ => {
            return Err(err(
                "schema does not actually forward to its selected callback",
            ))
        }
    };
    let parts: Vec<_> = body.into_iter().collect();
    if parts.len() != 8 {
        return Err(err(
            "schema requires context, fields, computed_companions, props_only",
        ));
    }
    let mut groups = Vec::new();
    for (pair, label) in
        parts
            .chunks_exact(2)
            .zip(["context", "fields", "computed_companions", "props_only"])
    {
        match pair {
            [TokenTree::Ident(i), TokenTree::Group(g)]
                if i == label && g.delimiter() == Delimiter::Brace =>
            {
                groups.push(g.stream())
            }
            _ => return Err(err(format!("missing/wrong schema section {label}"))),
        }
    }
    if !same(groups[0].clone(), "$($context)*") {
        return Err(err("caller context is not forwarded"));
    }
    if !same(groups[2].clone(), "(type_scale: $crate::TypeScale; equality memo) (spacing: $crate::SpacingScale; equality memo) (radius: $crate::RadiusScale; equality memo) (motion: $crate::MotionScale; equality memo) (dwell: $crate::DwellScale; equality memo) (density: $crate::Density; equality memo) (line_height_declared: bool; equality plain)") {
        return Err(err("computed companion contract changed"));
    }
    let mut rows = Vec::new();
    for token in groups[1].clone() {
        let TokenTree::Group(g) = token else {
            return Err(err("field row must be parenthesized"));
        };
        if g.delimiter() != Delimiter::Parenthesis {
            return Err(err("field row delimiter changed"));
        }
        rows.push(syn::parse2::<Row>(normalize_crate(g.stream())).map_err(|e| e.to_string())?);
    }
    let expected = [
        "color",
        "background",
        "font_family",
        "font_size",
        "font_weight",
        "font_style",
        "text_align",
        "line_height",
        "letter_spacing",
        "word_spacing",
        "text_decoration",
        "text_transform",
        "text_kind",
        "padding",
        "border",
        "corner_radius",
        "shadow",
        "outline",
        "wash",
        "opacity",
        "backdrop_material",
        "composition_isolation",
    ];
    let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
    if names != expected {
        return Err(err(
            "missing, duplicate, reordered or unreviewed common field row",
        ));
    }
    Ok((rows, groups[3].clone()))
}
const STYLE_MATCHER: &str = r#"context { $(#[$outer:meta])* }
 fields { $(($field:ident: $decl:ty => $computed:ty; tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
 read $read:ident; painted $painted:ident; style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
 computed_companions $companions:tt props_only $props_only:tt"#;
const PROPS_MATCHER: &str = r#"context { $(#[$outer:meta])* }
 fields { $(($field:ident: $decl:ty => $computed:ty; tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
 read $read:ident; painted $painted:ident; style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
 computed_companions $companions:tt props_only { $(($only:ident: $only_ty:ty; props_docs [$($only_docs:tt)*]))* }"#;
const EQ_MATCHER: &str = r#"context { $left:expr, $right:expr }
 fields { ($first:ident: $first_decl:ty => $first_computed:ty; tag $first_tag:ident; cascade $first_cascade:tt; resolve $first_resolve:ident;
 read $first_read:ident; painted $first_painted:ident; style_docs [$($first_style_docs:tt)*]; props_docs [$($first_props_docs:tt)*])
 $(($field:ident: $decl:ty => $computed:ty; tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
 read $read:ident; painted $painted:ident; style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
 computed_companions $companions:tt props_only $props_only:tt"#;
fn equality(owner: &str, file: &syn::File) -> Result<(), String> {
    let mut methods = Vec::new();
    for item in &file.items {
        if let syn::Item::Impl(i) = item {
            if type_text(&i.self_ty).ok().as_deref() != Some("Style")
                || !i
                    .trait_
                    .as_ref()
                    .is_some_and(|(_, p, _)| p.is_ident("PartialEq"))
            {
                continue;
            }
            for item in &i.items {
                if let syn::ImplItem::Fn(f) = item {
                    if f.sig.ident == "eq" {
                        methods.push(f);
                    }
                }
            }
        }
    }
    if methods.len() != 1 {
        return Err(err("one real Style PartialEq::eq required"));
    }
    let mac = match methods[0].block.stmts.as_slice() {
        [syn::Stmt::Expr(syn::Expr::Macro(m), None)] if schema_path(&m.mac.path) => &m.mac,
        _ => {
            return Err(err(
                "Style equality does not delegate its result to the schema",
            ))
        }
    };
    let (name, context) = callback(mac.tokens.clone())?;
    if !same(context, "self, other") {
        return Err(err("wrong equality receivers"));
    }
    let (matcher, body) = rule(owner, &name)?;
    if !same(matcher, EQ_MATCHER) || !same(body, "{ let Style { $first, $($field,)* } = $left; *$first == ($right).$first $(&& *$field == ($right).$field)* }") {
        return Err(err("equality callback no longer exhaustively compares every schema field with ordinary =="));
    }
    Ok(())
}
/// Return the fields only after proving the real generated declaration chain.
pub fn generated_fields(
    owner: &str,
    schema: &str,
    name: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let file = syn::parse_file(owner).map_err(|e| e.to_string())?;
    if file
        .items
        .iter()
        .any(|i| matches!(i, syn::Item::Struct(s) if s.ident == name))
    {
        return Err(err("unexpected literal twin of generated declaration"));
    }
    let invocations: Vec<_> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Macro(m) if m.ident.is_none() && schema_path(&m.mac.path) => Some(&m.mac),
            _ => None,
        })
        .collect();
    if invocations.len() != 1 {
        return Err(err(
            "one live top-level schema declaration invocation required",
        ));
    }
    let (callback_name, _) = callback(invocations[0].tokens.clone())?;
    let (matcher, body) = rule(owner, &callback_name)?;
    let (expected_matcher, expected_body) = match name {
        "Style" => (STYLE_MATCHER, "$(#[$outer])* #[derive(Clone, Debug, Default)] #[non_exhaustive] pub struct Style { $($($style_docs)* pub $field: Option<$decl>,)* }"),
        "StyleProps" => (PROPS_MATCHER, "$(#[$outer])* #[derive(Clone, Default)] #[non_exhaustive] pub struct StyleProps { $($($props_docs)* pub $field: Option<MaybeSignal<$decl>> ,)* $($($only_docs)* pub $only: Option<MaybeSignal<$only_ty>> ,)* }"),
        _ => return Err(err("reader accepts only the two generated declarations")),
    };
    if !same(matcher, expected_matcher) || !same(body, expected_body) {
        return Err(err("wrong declaration callback/field emission"));
    }
    let (rows, props_only) = sections(schema)?;
    struct Cursor {
        docs: String,
    }
    impl Parse for Cursor {
        fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
            let content;
            syn::parenthesized!(content in input);
            word(&content, "cursor")?;
            content.parse::<Token![:]>()?;
            let ty: Type = content.parse()?;
            if type_text(&ty).ok().as_deref() != Some("CursorIcon") {
                return Err(content.error("wrong cursor type"));
            }
            content.parse::<Token![;]>()?;
            word(&content, "props_docs")?;
            let docs = docs(&content)?;
            if !content.is_empty() {
                return Err(content.error("extra cursor tokens"));
            }
            Ok(Self { docs })
        }
    }
    let cursor = syn::parse2::<Cursor>(normalize_crate(props_only)).map_err(|e| e.to_string())?;
    if name == "Style" {
        equality(owner, &file)?;
    }
    let mut out = Vec::new();
    for row in rows {
        let ty = type_text(&row.ty)?;
        out.push((
            row.name,
            if name == "Style" {
                format!("Option<{ty}>")
            } else {
                format!("Option<MaybeSignal<{ty}>>")
            },
            if name == "Style" {
                row.style_docs
            } else {
                row.props_docs
            },
        ));
    }
    if name == "StyleProps" {
        out.push((
            "cursor".into(),
            "Option<MaybeSignal<CursorIcon>>".into(),
            cursor.docs,
        ));
    }
    Ok(out)
}
