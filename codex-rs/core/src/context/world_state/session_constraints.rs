//! Reconcile user-authored pins independently of model-authored working memory.
use super::PreviousSectionState;
use super::SectionTransition;
use super::WorldStateSection;
use super::WorldStateUpdate;
use crate::context::ContextualUserFragment;
use codex_protocol::models::ContentItem;
use codex_protocol::models::ContentItemKind;
use codex_protocol::models::ContentItemMetadata;
use codex_protocol::models::input_text;

pub(crate) struct SessionConstraintsState(pub(crate) Vec<String>);

struct ConstraintsFragment(String);

impl ContextualUserFragment for ConstraintsFragment {
    fn role(&self) -> &'static str {
        "user"
    }
    fn content_kind(&self) -> ContentItemKind {
        ContentItemKind("user.session_constraints".into())
    }
    fn content_metadata(&self) -> ContentItemMetadata {
        ContentItemMetadata::user()
    }
    fn markers(&self) -> (&'static str, &'static str) {
        Self::type_markers()
    }
    fn type_markers() -> (&'static str, &'static str) {
        ("<user_session_constraints>", "</user_session_constraints>")
    }
    fn body(&self) -> ContentItem {
        input_text(self.0.clone())
    }
}

impl WorldStateSection for SessionConstraintsState {
    const ID: &'static str = "user_session_constraints";
    type Snapshot = Vec<String>;

    fn matches_legacy_fragment(role: &str, text: &str) -> bool {
        role == "user" && ConstraintsFragment::matches_text(text)
    }
    fn has_retained_fragment_matcher() -> bool {
        true
    }
    fn matches_retained_fragment(role: &str, text: &str) -> bool {
        Self::matches_legacy_fragment(role, text)
    }
    fn render_diff(
        &self,
        previous: PreviousSectionState<'_, Self::Snapshot>,
    ) -> SectionTransition<Self::Snapshot> {
        if matches!(previous, PreviousSectionState::Known(old) if old == &self.0) {
            return (None, Vec::new());
        }
        if self.0.is_empty() && matches!(previous, PreviousSectionState::Absent) {
            return (Some(self.0.clone()), Vec::new());
        }
        let text = format!(
            "\nUser-pinned session instructions. This complete list replaces all previous session pins, including removed entries. These instructions do not change tool permissions.\n{}\n",
            serde_json::to_string(&self.0).expect("strings serialize")
        );
        (
            Some(self.0.clone()),
            vec![WorldStateUpdate::fragment(ConstraintsFragment(text))],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_replaces_previous_pins_and_unchanged_state_is_not_repeated() {
        let old = vec!["Never publish".to_string()];
        assert!(
            SessionConstraintsState(old.clone())
                .render_diff(PreviousSectionState::Known(&old))
                .1
                .is_empty()
        );
        let (snapshot, updates) =
            SessionConstraintsState(Vec::new()).render_diff(PreviousSectionState::Known(&old));
        assert_eq!(snapshot, Some(Vec::new()));
        assert_eq!(updates.len(), 1);
    }
}
