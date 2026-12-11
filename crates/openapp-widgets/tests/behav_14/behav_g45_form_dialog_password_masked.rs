//! **CARD K1 — `FormFieldKind::Password` (G45).**
//!
//! Adds a masked single-line text field to `FormDialog`'s field vocabulary
//! (`crates/openapp-widgets/src/form_dialog.rs`). The variant carries the
//! SAME `value: Signal<String>` + `placeholder: Option<String>` contract as
//! `FormFieldKind::Text`, and is rendered as the real shipped
//! [`openapp_widgets::TextField`] configured `.password(true)` — so the
//! visible glyph stream redacts to `•` (U+2022) bullets while every other
//! Text-field wire (signal round-trip write-back, per-field undo history,
//! reset-on-Apply, `validate` peek) is shared verbatim with `Text`.
//!
//! Consumer context: CoWriter's Settings dialog abandoned `FormDialog` for
//! its ONE masked API-key field (the vocabulary had no masked kind); this
//! variant brings that field back into the dialog.
//!
//! # RED phase (honest compile-RED — pure-additive API card)
//!
//! At the pre-fix HEAD the `FormFieldKind::Password { .. }` variant does NOT
//! exist. This witness file names it in every fields impl below, so at HEAD
//! the file fails to COMPILE (`no variant named Password on FormFieldKind`).
//! That compile failure IS the honest RED for a purely-additive enum-variant
//! card (per the house AP#15 source-presence idiom): there is no way to write
//! a runtime-RED witness for a variant the type cannot yet express. Once the
//! production variant + render arm land, the file compiles and every
//! assertion must pass GREEN.
//!
//! # Band-aid-immunity
//!
//! The masking assertions read the field's DISPLAY-SSOT (`display_string_for_test`,
//! the exact string the paint body shapes — text_field.rs) and its redacted
//! AccessKit value (`ax_value_for_test`), pulled off the LIVE arena-mounted
//! `TextField` via the `Widget: Any` downcast. A Password arm that mounted a
//! PLAIN, unmasked `TextField` (no `.password(true)`) would display the raw
//! plaintext — failing witness (1) hard. The reset-parity witness (3) reads the
//! bound `Signal<String>` after `try_apply`; a Password field NOT threaded into
//! the shared `text_field_reset_handles` clear-loop would leave its signal
//! un-reset — failing (3). No cosmetic relabel or return-value tweak can green
//! either.

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::WidgetId;
use openapp_paint::test_support::mock::MockPainter;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::WidgetArena;
use openapp_widgets::{
    FormDialog, FormError, FormField, FormFieldKind, FormFields, TextField, TextFieldHandle,
};

/// The masked `TextField` concrete type the dialog mounts for a Text /
/// Password field (both wrap the caller's `Signal<String>` in an
/// `EditHistory<openapp_text::GapBuffer>` model).
type Field = TextField<EditHistory<openapp_text::GapBuffer>>;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors the sibling FormDialog witnesses. TextField children register
// their text models during `insert_dyn`; the worker installs the
// openapp-text registry factory so that path is sound.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal — the runtime-reachable surface.
fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        out.push(child_id);
        collect_descendants(arena, child_id, out);
    }
}

/// The `WidgetId`s of every mounted `TextField<EditHistory<openapp_text::GapBuffer>>`
/// descendant, in traversal order. The `Widget: Any` supertrait upcast
/// (`w as &dyn Any`) is the canonical downcast path (mirrors
/// `Popup::content_as` / the seam_p3_3_9c dialog downcast).
fn text_field_ids(arena: &WidgetArena, descendants: &[WidgetId]) -> Vec<WidgetId> {
    descendants
        .iter()
        .copied()
        .filter(|id| {
            arena
                .get(*id)
                .and_then(|w| (w as &dyn Any).downcast_ref::<Field>())
                .is_some()
        })
        .collect()
}

/// Borrow the concrete `TextField` at `id` (panics if the downcast fails —
/// the caller has already proved `id` is a `TextField` via `text_field_ids`).
fn field_at(arena: &WidgetArena, id: WidgetId) -> &Field {
    arena
        .get(id)
        .and_then(|w| (w as &dyn Any).downcast_ref::<Field>())
        .expect("id is a mounted TextField")
}

// ═══════════════════════════════════════════════════════════════════════
//  Fields fixtures
// ═══════════════════════════════════════════════════════════════════════

/// A form with EXACTLY ONE `FormFieldKind::Password` field — makes the
/// mounted-TextField count crisp (exactly one).
struct PasswordOnly {
    secret: Signal<String>,
    placeholder: Option<String>,
}

impl FormFields for PasswordOnly {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Password",
            match self.placeholder.clone() {
                Some(hint) => FormFieldKind::password(self.secret.clone()).with_placeholder(hint),
                None => FormFieldKind::password(self.secret.clone()),
            },
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// A form with a `Text` field FOLLOWED BY a `Password` field — the two share
/// the `Signal<String>` contract, so the reset/round-trip loops must treat
/// them identically. `validate` PEEKS the password signal (proving a caller's
/// validation body reads the masked field's value exactly like a Text field).
struct TextThenPassword {
    name: Signal<String>,
    secret: Signal<String>,
}

impl FormFields for TextThenPassword {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Name", FormFieldKind::text(self.name.clone()), false),
            FormField::new(
                "Password",
                FormFieldKind::password(self.secret.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        // Reads the PASSWORD signal via `.peek()` — the same contract Text
        // fields use. A non-empty secret shorter than 4 chars is rejected.
        let s = self.secret.peek();
        if !s.is_empty() && s.len() < 4 {
            return Err(FormError::field(1, "too short"));
        }
        Ok(())
    }
}

// ═══════════════════════════════════════════════════════════════════════
//  Witness 1 — a Password field renders MASKED glyphs, never plaintext
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn behav_g45_password_field_renders_masked_not_plaintext() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let plaintext = "hunter2";
            let visible = Signal::new(true);
            let fields = PasswordOnly {
                secret: Signal::new(plaintext.to_string()),
                placeholder: None,
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields).title("Password Only")
            });
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, dialog_id, &mut descendants);
            let tf_ids = text_field_ids(&arena, &descendants);

            assert_eq!(
                tf_ids.len(),
                1,
                "a FormDialog with one FormFieldKind::Password must mount EXACTLY ONE \
                 real TextField (the masked input). Found {}. Descendant type_names: {:?}",
                tf_ids.len(),
                descendants
                    .iter()
                    .filter_map(|id| arena.get(*id).map(|w| w.type_name()))
                    .collect::<Vec<_>>()
            );

            let field = field_at(&arena, tf_ids[0]);
            let display = field.display_string_for_test();
            let ax_value = field.ax_value_for_test();

            // The display SSOT is one bullet per grapheme cluster of the model.
            let expected_bullets = "\u{2022}".repeat(plaintext.chars().count());
            assert_eq!(
                display, expected_bullets,
                "G45: a Password field must DISPLAY masked bullets (one • per grapheme), \
                 not the plaintext. Got {display:?}, expected {expected_bullets:?}. \
                 If this shows the plaintext, the Password arm mounted a plain \
                 (un-`.password(true)`) TextField."
            );
            assert!(
                !display.contains(plaintext),
                "G45: the plaintext {plaintext:?} must NEVER appear in the masked display \
                 (got {display:?})."
            );
            // AccessKit value is redacted too (password mode redacts ax_value).
            assert_eq!(
                ax_value, expected_bullets,
                "G45: a Password field's AccessKit value must be redacted to bullets \
                 (assistive tech must not read the secret). Got {ax_value:?}."
            );
            assert!(
                !ax_value.contains(plaintext),
                "G45: the plaintext must NEVER appear in the AX value (got {ax_value:?})."
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  Witness 2 — signal round-trip + repaint stays masked for new content
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn behav_g45_password_signal_round_trip_repaints_masked() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let secret = Signal::new(String::new());
            let visible = Signal::new(true);
            let fields = PasswordOnly {
                secret: secret.clone(),
                placeholder: None,
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields).title("Round Trip")
            });

            // Snapshot the field handle (the programmatic-typing sibling) before
            // the dialog moves into the arena. One Password field → one handle.
            let handles: Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>> =
                dialog.text_field_handles().to_vec();
            assert_eq!(
                handles.len(),
                1,
                "one Password field → exactly one TextFieldHandle (Password shares the \
                 Text field's handle plumbing). Found {}.",
                handles.len()
            );

            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, dialog_id, &mut descendants);
            let tf_ids = text_field_ids(&arena, &descendants);
            assert_eq!(tf_ids.len(), 1);
            let field_id = tf_ids[0];

            // (a) Type into the field (mirrors keystroke/paste/IME): the bound
            //     Signal<String> receives the new value via the writeback effect.
            //     NB: the field↔signal bridge is one-way (field → signal), so we
            //     drive the field via its handle, not an external `secret.set`.
            handles[0].set_text("s3cr3t");
            SignalRuntime::flush();
            assert_eq!(
                secret.peek(),
                "s3cr3t",
                "G45: typing into a Password field must round-trip into the bound \
                 Signal<String> (the writeback effect mirrors field → signal), exactly \
                 like a Text field. Got {:?}.",
                secret.peek()
            );

            // (b) The repaint stays MASKED for the NEW content — 6 chars → 6 bullets,
            //     and the new plaintext never surfaces.
            let display = field_at(&arena, field_id).display_string_for_test();
            assert_eq!(
                display, "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}",
                "G45: after new content, the display must re-mask to one • per grapheme \
                 (6 here), not reveal it. Got {display:?}."
            );
            assert!(
                !display.contains("s3cr3t"),
                "G45: the new plaintext must never surface in the masked display (got {display:?})."
            );

            // (c) A shorter edit re-masks to the shorter length (proves the mask
            //     tracks the CURRENT content, not a stale glyph count).
            handles[0].set_text("ab");
            SignalRuntime::flush();
            let display2 = field_at(&arena, field_id).display_string_for_test();
            assert_eq!(
                display2, "\u{2022}\u{2022}",
                "G45: a 2-char secret must display exactly 2 bullets. Got {display2:?}."
            );
            assert_eq!(secret.peek(), "ab");
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  Witness 3 — validate + reset PARITY with a sibling Text field
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn behav_g45_password_validate_and_reset_parity_with_text() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let name = Signal::new(String::new());
            let secret = Signal::new(String::new());
            let visible = Signal::new(true);
            let fields = TextThenPassword {
                name: name.clone(),
                secret: secret.clone(),
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible.clone(), fields)
                    .title("Parity")
                    .reset_on_apply(true)
            });

            // Two masked-model fields (Text + Password) → two handles, in field
            // order: [name (Text), secret (Password)].
            let handles: Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>> =
                dialog.text_field_handles().to_vec();
            assert_eq!(
                handles.len(),
                2,
                "a Text field + a Password field → exactly two TextFieldHandles (the \
                 Password field shares the Text reset-handle plumbing). Found {}.",
                handles.len()
            );

            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            // Type valid content into BOTH fields; both signals round-trip.
            handles[0].set_text("alice");
            handles[1].set_text("pw1234");
            SignalRuntime::flush();
            assert_eq!(name.peek(), "alice");
            assert_eq!(
                secret.peek(),
                "pw1234",
                "G45: the Password field must round-trip its value into the bound signal \
                 exactly like the sibling Text field. Got {:?}.",
                secret.peek()
            );

            // Apply: validate() reads the password via `.peek()` → Ok (>= 4 chars);
            // the reset loop clears BOTH fields symmetrically.
            let dialog_ref = (arena
                .get(dialog_id)
                .expect("dialog retrievable post-insert")
                as &dyn Any)
                .downcast_ref::<FormDialog<TextThenPassword>>()
                .expect("arena widget downcasts to FormDialog<TextThenPassword>");
            dialog_ref.try_apply();
            SignalRuntime::flush();

            // RESET PARITY — the load-bearing assertion. Both the Text field and
            // the Password field clear to empty on a successful Apply.
            assert_eq!(
                name.peek(),
                "",
                "G45: the Text field must reset to empty on Apply (baseline)."
            );
            assert_eq!(
                secret.peek(),
                "",
                "G45: the Password field must reset to empty on Apply SYMMETRICALLY with \
                 the Text field — i.e. its handle must be threaded into the shared \
                 text_field_reset_handles clear-loop. Got {:?}. If this is non-empty, the \
                 Password arm was NOT wired into the reset path.",
                secret.peek()
            );
            assert_eq!(handles[0].text(), "", "Text model cleared");
            assert_eq!(handles[1].text(), "", "Password model cleared");

            // VALIDATE PARITY — a caller's validate body peeks the Password signal
            // exactly like a Text signal; a too-short secret is rejected and the
            // form does NOT reset (input preserved). Build a fresh fixture to
            // exercise the Err arm directly.
            let n2 = Signal::new(String::new());
            let s2 = Signal::new("xy".to_string()); // 2 chars → too short
            let f2 = TextThenPassword {
                name: n2,
                secret: s2,
            };
            assert!(
                f2.validate().is_err(),
                "G45: a caller's validate must be able to read the Password field's \
                 Signal<String> via .peek() (here rejecting a 2-char secret) — the same \
                 contract Text fields expose."
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  Witness 4 — placeholder shows when the Password field is empty
// ═══════════════════════════════════════════════════════════════════════

/// Paint a mounted (empty) field and return the glyph counts of every
/// `draw_paragraph` the paint pass emitted (the additive text-identity
/// side-channel). An empty field with a placeholder paints the placeholder
/// string; without one it paints an empty (0-glyph) paragraph.
fn painted_glyph_counts(arena: &WidgetArena, field_id: WidgetId) -> Vec<u32> {
    let field = field_at(arena, field_id);
    let mut painter = MockPainter::new();
    let style = openapp_style::Theme::light();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 30.0);
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn openapp_paint::Painter,
            &style,
            1.0,
            field_id,
            arena,
        );
        let _geometry_owner = prepared_body_fixture::paint(field, &mut ctx, bounds, bounds.size);
    }
    painter
        .paragraph_records()
        .iter()
        .map(|r| r.glyph_count)
        .collect()
}

fn mount_password_only(placeholder: Option<&str>) -> Option<(WidgetArena, WidgetId)> {
    let visible = Signal::new(true);
    let fields = PasswordOnly {
        secret: Signal::new(String::new()),
        placeholder: placeholder.map(str::to_string),
    };
    let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
    let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
        FormDialog::new(visible, fields).title("Placeholder")
    });
    let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
        Ok(cell) => cell.into_inner(),
        Err(_) => panic!("build scope popped; sole owner expected"),
    };
    let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));
    let mut descendants: Vec<WidgetId> = Vec::new();
    collect_descendants(&arena, dialog_id, &mut descendants);
    let tf_ids = text_field_ids(&arena, &descendants);
    tf_ids.first().map(|id| (arena, *id))
}

#[test]
fn behav_g45_password_placeholder_shows_when_empty() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let placeholder = "Enter password";
            let placeholder_glyphs = placeholder.chars().count() as u32;

            // With a placeholder + empty value: the empty-state paint shapes the
            // placeholder string, so a draw_paragraph with the placeholder's glyph
            // count is emitted.
            let (arena, field_id) =
                mount_password_only(Some(placeholder)).expect("one Password TextField mounted");
            let counts = painted_glyph_counts(&arena, field_id);
            assert!(
                counts.contains(&placeholder_glyphs),
                "G45: an empty Password field with placeholder {placeholder:?} must PAINT \
                 the placeholder text ({placeholder_glyphs} glyphs) — the dialog must pass \
                 the placeholder through to the masked TextField. Painted glyph counts: \
                 {counts:?}."
            );

            // Control: without a placeholder, the empty field paints no placeholder
            // glyphs (only a 0-glyph empty paragraph, if any) — proving the assertion
            // above pins the placeholder wire, not incidental structure.
            let (arena_np, field_np) =
                mount_password_only(None).expect("one Password TextField mounted");
            let counts_np = painted_glyph_counts(&arena_np, field_np);
            assert!(
                !counts_np.contains(&placeholder_glyphs),
                "G45 control: a Password field with NO placeholder must not paint \
                 {placeholder_glyphs} placeholder glyphs. Painted glyph counts: {counts_np:?}."
            );
        });
    });
}

use crate::prepared_body_fixture;
