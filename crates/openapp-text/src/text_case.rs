//! Explicit native case edits over the canonical mapped text emitter.
use openapp_style::TextTransform;
/// Authored casing policy. The application selects it; ambient UI locale never
/// changes source. Root retains current Unicode/Rust default mapping. These
/// closed tailorings do not claim all language-specific editorial conventions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocCasePolicy {
    /// Default full Unicode casing, including contextual final sigma.
    #[default]
    Root,
    /// Turkish/Azeri dotted-I contextual casing.
    Turkic,
    /// Lithuanian retention/removal of a dot under additional accents.
    Lithuanian,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaseOperation {
    Transform(TextTransform),
    Sentence,
    Toggle,
}
/// Closed source-edit request; standard transforms reuse the one TextTransform
/// vocabulary. Sentence/Toggle are editing operations, not a second display enum.
/// Paragraphs, selection edges and semantic atoms remain context barriers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocCaseEdit {
    pub(crate) operation: CaseOperation,
    pub(crate) policy: DocCasePolicy,
}
impl DocCaseEdit {
    /// Use one existing canonical transform with root casing policy.
    pub fn new(transform: TextTransform) -> Self {
        Self {
            operation: CaseOperation::Transform(transform),
            policy: DocCasePolicy::Root,
        }
    }
    /// Uppercase the first cased grapheme of each UAX29 sentence and lowercase the
    /// remainder. Editorial abbreviation/language selection remains app policy.
    pub fn sentence() -> Self {
        Self {
            operation: CaseOperation::Sentence,
            policy: DocCasePolicy::Root,
        }
    }
    /// Uppercase original lowercase scalars and lowercase original uppercase or
    /// titlecase scalars. Expansions mean this is not an involution; Undo is exact.
    pub fn toggle() -> Self {
        Self {
            operation: CaseOperation::Toggle,
            policy: DocCasePolicy::Root,
        }
    }
    /// Select an explicit supported authored policy, independent of UI locale.
    pub fn with_policy(mut self, policy: DocCasePolicy) -> Self {
        self.policy = policy;
        self
    }
    /// The retained explicit policy; no implicit language detection occurs.
    pub fn policy(self) -> DocCasePolicy {
        self.policy
    }
}
openapp_geo::reflexive_eq!(DocCaseEdit);
openapp_geo::reflexive_eq!(DocCasePolicy);

#[cfg(test)]
mod tests {
    use super::*;
    fn apply(s: &str, request: DocCaseEdit) -> String {
        crate::style::fold_case_request(s, request, None, true)
    }
    #[test]
    fn g263_default_capitalization_keeps_final_sigma_context() {
        use crate::TextTransformExt;
        assert_eq!(TextTransform::Capitalize.apply("ΟΣ"), "Ος");
        assert_eq!(TextTransform::Capitalize.apply("ΟΣ'"), "Ος'");
        assert_eq!(TextTransform::Capitalize.apply("don't stop"), "Don't Stop");
        assert_eq!(TextTransform::Capitalize.apply("α\u{345}"), "ΑΙ");
        assert_eq!(
            apply(
                "i\u{307}\u{301}",
                DocCaseEdit::new(TextTransform::Capitalize).with_policy(DocCasePolicy::Lithuanian)
            ),
            "I\u{301}"
        );
    }
    #[test]
    fn g263_sentence_toggle_and_explicit_turkic_lithuanian_policies_share_mapped_origins() {
        assert_eq!(
            apply("hELLO. WORLD!", DocCaseEdit::sentence()),
            "Hello. World!"
        );
        assert_eq!(apply("aBß", DocCaseEdit::toggle()), "AbSS");
        assert_eq!(
            apply(
                "IİI\u{307}ı",
                DocCaseEdit::new(TextTransform::Lowercase).with_policy(DocCasePolicy::Turkic)
            ),
            "ıiiı"
        );
        assert_eq!(
            apply(
                "iı",
                DocCaseEdit::new(TextTransform::Uppercase).with_policy(DocCasePolicy::Turkic)
            ),
            "İI"
        );
        assert_eq!(
            apply(
                "I\u{301}",
                DocCaseEdit::new(TextTransform::Lowercase).with_policy(DocCasePolicy::Lithuanian)
            ),
            "i\u{307}\u{301}"
        );
        assert_eq!(
            apply(
                "i\u{307}\u{301}",
                DocCaseEdit::new(TextTransform::Uppercase).with_policy(DocCasePolicy::Lithuanian)
            ),
            "I\u{301}"
        );
        let mut cuts = Vec::new();
        let out = crate::style::fold_case_request(
            "I\u{307}",
            DocCaseEdit::new(TextTransform::Lowercase).with_policy(DocCasePolicy::Turkic),
            Some(&mut cuts),
            true,
        );
        assert_eq!(out, "i");
        assert_eq!(cuts, vec![(1, 1), (3, 1)]);
    }
}
