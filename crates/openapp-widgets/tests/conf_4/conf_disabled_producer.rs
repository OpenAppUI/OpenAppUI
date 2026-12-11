//! **One DISABLED input per node, read by the RUNTIME** (card `w3-05`).
//!
//! A widget's `.disabled(..)` builder writes a storage; the runtime's DISABLED
//! producer reads `Widget::disabled_source()`; focus, input, the cursor, the
//! accessibility tree and paint read the bit it writes. Two traits' worth of
//! methods naming one storage cannot be made unrepresentable in stable Rust
//! (the family-1 finding for `style_properties`), and `disabled_source` has a
//! `None` default — so a forgotten override would make `.disabled(..)` lose
//! focus, input and AX SILENTLY. These arms are the mechanism:
//!
//! 1. every `.disabled(..)` builder writes the storage the node's
//!    `disabled_source` hands the runtime (a pre-mount builder moves it into the
//!    widget it builds) — with NEGATIVE controls: a missing hook and a hook
//!    naming another field both fail;
//! 2. every wrapper that forwards `Widget` methods to an inner widget forwards
//!    `disabled_source` too;
//! 3. every layout container an author groups controls with offers subtree
//!    disable, in the shared shape;
//! 4. no paint body PRODUCES the bit (`poll_disabled`) or reads its own
//!    disabled input — the bit is the one reader, or an inherited disable
//!    would miss the widget.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use crate::style_support::scan::{
    all_source_files, impl_blocks, production_lines, widgets_src, ImplBlock,
};

/// The storage path a `self.…` expression names: identifier / dot run after
/// `self.`, with trailing accessor calls (`.clone()`, `.borrow()`, …) dropped.
/// `self.engine.is_disabled.borrow().clone()` → `engine.is_disabled`.
fn storage_path(expr: &str) -> Option<String> {
    let (_, after) = expr.split_once("self.")?;
    let run: String = after
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
        .collect();
    let mut segs: Vec<&str> = run.split('.').filter(|s| !s.is_empty()).collect();
    while segs
        .last()
        .is_some_and(|s| matches!(*s, "clone" | "borrow" | "borrow_mut" | "get" | "peek"))
    {
        segs.pop();
    }
    (!segs.is_empty()).then(|| segs.join("."))
}

// U4-4: an owned permission adapter returns the same source through its
// named reader. Delegating widget builders keep their original path check.
fn hooked_storage(expr: &str) -> Option<String> {
    storage_path(expr).map(|path| {
        path.strip_suffix(".disabled_source")
            .unwrap_or(&path)
            .to_owned()
    })
}
fn last_identifier(text: &str) -> String {
    text.trim_end()
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}
/// A builder may transfer its owner into an Rc adapter, then move that adapter
/// into the mounted widget. Follow both named fields; no editor allow-list.
fn shared_owner_transfer(build: &str, storage: &str) -> Option<String> {
    let marker = format!("Rc::clone(&self.{storage})");
    let at = build.find(&marker)?;
    let prefix = &build[..at];
    let inner = last_identifier(prefix.rsplit_once(':')?.0);
    let owner = prefix.rsplit_once("let ")?.1.split_once('=')?.0.trim();
    let suffix = &build[at + marker.len()..];
    let moved = format!(": {owner},");
    let field_at = suffix.find(&moved)?;
    let outer = last_identifier(&suffix[..field_at]);
    (!inner.is_empty() && !outer.is_empty()).then(|| format!("{outer}.{inner}"))
}

/// The body of `fn <name>(` inside `text`, by brace balance (first match).
fn fn_body<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("fn {name}("))?;
    let rest = &text[start..];
    let open = rest.find('{')?;
    let mut depth = 0usize;
    for (i, c) in rest[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[..open + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The storage a `.disabled(..)` builder writes: the LAST assignment to a
/// `self.…` place whose right-hand side mentions the parameter (SplitButton
/// also hands the value to its two parts before storing its own).
/// A builder that DELEGATES to a wrapped widget's own builder —
/// `self.<field> = self.<field>.disabled(<param>)` — names that field. Its
/// storage is the wrapped widget's (whose own builder this arm reads too), so
/// the wrapper's hook must forward to the SAME field's `disabled_source()`.
fn builder_delegate(body: &str) -> Option<String> {
    let param = body
        .split_once("fn disabled(")
        .and_then(|(_, r)| r.split_once(':'))
        .map(|(p, _)| {
            p.trim()
                .trim_start_matches("mut ")
                .trim_start_matches("self,")
                .trim()
                .to_string()
        })?;
    body.split(';').find_map(|stmt| {
        let (lhs, rhs) = stmt.split_once(" = ")?;
        let field = storage_path(lhs)?;
        (rhs.trim() == format!("self.{field}.disabled({param})")).then_some(field)
    })
}

fn builder_storage(body: &str) -> Option<String> {
    let param = body
        .split_once("fn disabled(")
        .and_then(|(_, r)| r.split_once(':'))
        .map(|(p, _)| {
            p.trim()
                .trim_start_matches("mut ")
                .trim_start_matches("self,")
                .trim()
                .to_string()
        })?;
    // The shared owner setter consumes the input; mounted lookup must
    // still return that exact owner.
    if let Some((prefix, after)) = body.split_once(".set_disabled(") {
        if after
            .split_once(')')
            .is_some_and(|(argument, _)| argument.contains(param.as_str()))
        {
            return storage_path(prefix);
        }
    }
    let mut last = None;
    for stmt in body.split(';') {
        let Some((lhs, rhs)) = stmt.split_once(" = ") else {
            continue;
        };
        if lhs.contains("self.") && rhs.contains(param.as_str()) {
            last = storage_path(lhs);
        }
    }
    last
}

/// One finding per `.disabled(..)` builder whose storage the runtime cannot
/// read. Pure over `(file, text)` pairs so the controls can feed it fixtures.
fn disabled_storage_findings(files: &[(String, String)]) -> (usize, Vec<String>) {
    let mut builders = 0usize;
    let mut out = Vec::new();
    for (file, text) in files {
        let blocks: Vec<ImplBlock> = impl_blocks(text);
        for block in blocks
            .iter()
            .filter(|b| b.body.contains("pub fn disabled("))
        {
            builders += 1;
            let Some(body) = fn_body(&block.body, "disabled") else {
                continue;
            };
            // A delegating wrapper: its storage is the wrapped widget's, and its
            // own mounted hook must forward to that widget's hook.
            if let Some(field) = builder_delegate(body) {
                let forwarded = blocks
                    .iter()
                    .find(|b| b.ty == block.ty && b.trait_name == "Widget")
                    .and_then(|w| fn_body(&w.body, "disabled_source"))
                    .and_then(storage_path)
                    .is_some_and(|p| p == format!("{field}.disabled_source"));
                if !forwarded {
                    out.push(format!(
                        "{file}: `{}::disabled` delegates to `self.{field}` but its \
                         `disabled_source` does not forward to `self.{field}.disabled_source()`",
                        block.ty
                    ));
                }
                continue;
            }
            let Some(mut storage) = builder_storage(body) else {
                out.push(format!(
                    "{file}: `{}::disabled` stores its input in no `self.…` place this \
                     arm can read",
                    block.ty
                ));
                continue;
            };
            // The widget that is MOUNTED: the type itself, or — for a pre-mount
            // builder — any widget in the file whose `build()` receives it.
            let own_widget = blocks
                .iter()
                .find(|b| b.ty == block.ty && b.trait_name == "Widget");
            let (node, via) = match own_widget {
                Some(w) => (Some(w), String::new()),
                None => {
                    let build = fn_body(&block.body, "build").or_else(|| {
                        blocks
                            .iter()
                            .filter(|b| b.ty == block.ty)
                            .find_map(|b| fn_body(&b.body, "build"))
                    });
                    let moved = build.is_some_and(|b| b.contains(&format!("self.{storage}")));
                    if !moved {
                        out.push(format!(
                            "{file}: `{}` is a pre-mount builder whose `build()` does not \
                             move `self.{storage}` into the widget — `.disabled(..)` would \
                             be dropped at mount",
                            block.ty
                        ));
                        continue;
                    }
                    if let Some(transferred) =
                        build.and_then(|b| shared_owner_transfer(b, &storage))
                    {
                        storage = transferred;
                    }
                    let hooked = blocks.iter().find(|b| {
                        b.trait_name == "Widget"
                            && fn_body(&b.body, "disabled_source")
                                .and_then(hooked_storage)
                                .is_some_and(|p| p == storage)
                    });
                    (hooked, format!(" (built from `{}`)", block.ty))
                }
            };
            let Some(node) = node else {
                out.push(format!(
                    "{file}: no mounted widget hands the runtime `self.{storage}` from \
                     `disabled_source`{via} — `.disabled(..)` would lose focus, input \
                     and AX silently"
                ));
                continue;
            };
            match fn_body(&node.body, "disabled_source").map(hooked_storage) {
                None => out.push(format!(
                    "{file}: `{}` has `.disabled(..)` but no `disabled_source` — the \
                     `None` default would make it invisible to the runtime",
                    node.ty
                )),
                Some(Some(hooked)) if hooked == storage => {}
                Some(hooked) => out.push(format!(
                    "{file}: `{}::disabled` writes `self.{storage}` but `disabled_source` \
                     hands the runtime {hooked:?}",
                    node.ty
                )),
            }
        }
    }
    (builders, out)
}

fn production_files() -> Vec<(String, String)> {
    all_source_files()
        .into_iter()
        .filter(|f| !crate::rda_source::is_inlined_module(widgets_src().join(f)))
        .map(|f| {
            let text =
                crate::rda_source::read_to_string(widgets_src().join(&f)).expect("read source");
            (f, text)
        })
        .collect()
}

#[test]
fn every_disabled_builder_is_the_storage_the_runtime_reads() {
    let (builders, findings) = disabled_storage_findings(&production_files());
    assert!(
        builders >= 28,
        "harness control: {builders} `.disabled(..)` builders found — 23 controls + 5 \
         layout containers exist, so fewer means the reader is broken"
    );
    assert!(
        findings.is_empty(),
        "{} `.disabled(..)` builder(s) the runtime cannot read:\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

/// NEGATIVE controls: the reader fails a widget whose hook is missing, one
/// whose hook names another field and a delegating wrapper whose hook forwards
/// elsewhere, and passes the four real shapes (node / RefCell / Option
/// storage, and a wrapper delegating to its wrapped widget's builder + hook).
#[test]
fn control_the_disabled_storage_reader_fails_a_missing_or_wrong_hook() {
    const MISSING: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.is_disabled = disabled.into();\n        self\n    }\n}\nimpl Widget for Probe {\n    fn paint(&self) {}\n}\n";
    const WRONG: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.is_disabled = disabled.into();\n        self\n    }\n}\nimpl Widget for Probe {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        Some(self.other.clone())\n    }\n}\n";
    const NODE: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.is_disabled = disabled.into();\n        self\n    }\n}\nimpl Widget for Probe {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        Some(self.is_disabled.clone())\n    }\n}\n";
    const CELL: &str = "impl<T: Number> Probe<T> {\n    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        *self.engine.is_disabled.borrow_mut() = disabled.into();\n        self\n    }\n}\nimpl<T: Number> Widget for Probe<T> {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        Some(self.engine.is_disabled.borrow().clone())\n    }\n}\n";
    const OPTION: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.disabled = Some(disabled.into());\n        self\n    }\n}\nimpl Widget for Probe {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        self.disabled.clone()\n    }\n}\n";
    const DELEGATE: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.body = self.body.disabled(disabled);\n        self\n    }\n}\nimpl Widget for Probe {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        self.body.disabled_source()\n    }\n}\n";
    const DELEGATE_ELSEWHERE: &str = "impl Probe {\n    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {\n        self.body = self.body.disabled(disabled);\n        self\n    }\n}\nimpl Widget for Probe {\n    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {\n        self.other.disabled_source()\n    }\n}\n";
    for (name, src, expect_clean) in [
        ("missing hook", MISSING, false),
        ("wrong field", WRONG, false),
        ("delegate forwarded", DELEGATE, true),
        (
            "delegate, hook forwards elsewhere",
            DELEGATE_ELSEWHERE,
            false,
        ),
        ("node", NODE, true),
        ("RefCell storage", CELL, true),
        ("Option storage", OPTION, true),
    ] {
        let (n, findings) = disabled_storage_findings(&[("probe.rs".into(), src.into())]);
        assert_eq!(n, 1, "control `{name}`: one builder read");
        assert_eq!(
            findings.is_empty(),
            expect_clean,
            "control `{name}`: findings {findings:?}"
        );
    }
}

/// Every `impl … Widget for` that forwards `style_properties` to an INNER
/// widget (the `Box<dyn Widget>` blanket, and anything shaped like it) forwards
/// `disabled_source` too — a bare default there would hide every wrapped
/// widget's `.disabled(..)`. Derived from source, both crates.
#[test]
fn every_forwarding_wrapper_forwards_disabled_source() {
    let widget_src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-widget/src/widget.rs");
    let mut texts = production_files();
    texts.push((
        "openapp-widget/src/widget.rs".into(),
        fs::read_to_string(&widget_src).expect("read widget.rs"),
    ));
    let mut forwarders = 0usize;
    let mut offenders = Vec::new();
    for (file, text) in &texts {
        for block in impl_blocks(text)
            .into_iter()
            .filter(|b| b.trait_name == "Widget")
        {
            let forwards_props = fn_body(&block.body, "style_properties")
                .is_some_and(|b| b.contains(".style_properties()"));
            if !forwards_props {
                continue;
            }
            forwarders += 1;
            let forwards_disabled = fn_body(&block.body, "disabled_source")
                .is_some_and(|b| b.contains(".disabled_source()"));
            if !forwards_disabled {
                offenders.push(format!(
                    "{file}: `impl Widget for {}` forwards `style_properties` to an inner \
                     widget but not `disabled_source`",
                    block.ty
                ));
            }
        }
    }
    assert!(
        forwarders >= 1,
        "harness control: the `Box<dyn Widget>` forwarder was not found"
    );
    assert!(offenders.is_empty(), "{}", offenders.join("\n  "));
}

/// The containers an author groups controls with — the form-fieldset case —
/// each offer subtree disable, in the one shared shape.
#[test]
fn every_layout_container_offers_subtree_disable() {
    const SET: [(&str, &str); 5] = [
        ("container.rs", "Container"),
        ("column.rs", "Column"),
        ("row.rs", "Row"),
        ("stack.rs", "Stack"),
        ("group_box.rs", "GroupBox"),
    ];
    let mut missing = Vec::new();
    for (file, ty) in SET {
        let text = fs::read_to_string(widgets_src().join(file)).expect("read container");
        let shaped = impl_blocks(&text).into_iter().any(|b| {
            b.ty == ty
                && b.trait_name.is_empty()
                && b.body.contains(
                    "pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self",
                )
        });
        if !shaped {
            missing.push(format!(
                "{file}: `{ty}` has no `.disabled(..)` in the shared shape"
            ));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n  "));
}

/// The bodies that run inside the paint / geometry passes.
const PAINT_PASS_FNS: [&str; 3] = ["paint", "prepare_geometry", "prepare_detached_geometry"];

/// No widget PRODUCES the DISABLED bit: the runtime does, before the tab ring
/// is built. A paint-time `poll_disabled` either duplicates it or — the
/// ProgressBar / Spinner shape, `poll_disabled(id, false)` — wipes an
/// inherited disable every frame.
#[test]
fn no_widget_produces_the_disabled_bit() {
    let mut offenders = Vec::new();
    for (file, text) in production_files() {
        for (n, code) in production_lines(&text) {
            if code.contains("poll_disabled(") {
                offenders.push(format!("{file}:{n}: `{}`", code.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} paint-time DISABLED producer(s) — the runtime owns the bit (card w3-05):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// No paint-pass body reads the widget's OWN disabled input: a widget inside a
/// disabled container is disabled with its own input `false`, so only the bit
/// (`read_pseudo_state(ctx).disabled`) is the truth in paint.
#[test]
fn no_paint_pass_reads_its_own_disabled_input() {
    let mut offenders = Vec::new();
    for (file, text) in production_files() {
        for block in impl_blocks(&text) {
            for name in PAINT_PASS_FNS {
                let Some(body) = fn_body(&block.body, name) else {
                    continue;
                };
                for line in xtask::walk::lex(body)
                    .expect("source-presence input must lex")
                    .without_comments()
                    .lines()
                {
                    let t = line.trim();
                    if t.contains("self.is_disabled") || t.contains("self.disabled.") {
                        offenders.push(format!("{file}: `{}::{name}`: `{t}`", block.ty));
                    }
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} paint-pass read(s) of a widget's own disabled input — read the runtime's \
         bit instead, or an inherited disable misses the widget:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control for the two source arms and the path reader.
#[test]
fn control_the_source_readers_discriminate() {
    assert_eq!(
        storage_path("Some(self.engine.is_disabled.borrow().clone())").as_deref(),
        Some("engine.is_disabled")
    );
    assert_eq!(
        storage_path("self.disabled.clone()").as_deref(),
        Some("disabled")
    );
    let paint = "impl Widget for Probe {\n    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {\n        let d = self.is_disabled.get();\n    }\n}\n";
    let blocks = impl_blocks(paint);
    let body = fn_body(&blocks[0].body, "paint").expect("control: paint body found");
    assert!(
        body.contains("self.is_disabled"),
        "control: a paint read is seen"
    );
}

#[test]
fn control_shared_permission_owner_transfer_rejects_a_different_owner() {
    let good = r#"impl Builder {
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.gate.set_disabled(disabled.into()); self
    }
    fn build(self) -> Editor {
        let owner = Rc::new(Ops { input: Rc::clone(&self.gate) });
        Editor { actions: owner, }
    }
}
impl Widget for Editor {
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.actions.input.disabled_source())
    }
}
"#;
    let (count, findings) = disabled_storage_findings(&[("owner.rs".into(), good.into())]);
    assert_eq!(count, 1);
    assert!(findings.is_empty(), "{findings:?}");
    let bad = good.replace(
        "self.actions.input.disabled_source()",
        "self.other.input.disabled_source()",
    );
    assert_eq!(
        disabled_storage_findings(&[("owner.rs".into(), bad)])
            .1
            .len(),
        1
    );
    let lost = good.replace("actions: owner,", "unrelated: other,");
    assert_eq!(
        disabled_storage_findings(&[("owner.rs".into(), lost)])
            .1
            .len(),
        1
    );
}
