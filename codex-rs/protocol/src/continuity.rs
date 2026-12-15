//! Versioned session continuity records carried by thread-store attachments.
//! Model claims are deliberately separate from runtime verification evidence.

use crate::ThreadId;
use serde::Deserialize;
use serde::Serialize;

pub const HANDOFF_ATTACHMENT_TYPE: &str = "codex.handoff.v1";
pub const VERIFICATION_ATTACHMENT_TYPE: &str = "codex.verification.v1";
pub const CONTEXT_ATTACHMENT_TYPE: &str = "codex.context.v1";
pub const CONSTRAINTS_ATTACHMENT_TYPE: &str = "codex.constraints.v1";

/// User-authored session instructions, kept separate from model-authored notes.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SessionConstraints {
    pub schema_version: u32,
    pub revision: u64,
    pub items: Vec<String>,
}

impl Default for SessionConstraints {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 0,
            items: Vec::new(),
        }
    }
}

impl SessionConstraints {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema_version != 1
            || self.items.len() > 16
            || self
                .items
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 1024)
            || self.items.iter().map(String::len).sum::<usize>() > 8192
        {
            return Err(
                "Session constraints allow at most 16 non-empty entries, 1024 UTF-8 bytes each and 8192 bytes total (schema version 1).",
            );
        }
        Ok(())
    }

    /// Selects the highest stored revision. Only that revision must be valid and unique:
    /// older (even malformed) revisions are superseded, so writing a newer revision always
    /// recovers a thread. A payload whose revision cannot be read is an error because it
    /// could be the newest one.
    pub fn latest<'a>(
        payloads: impl Iterator<Item = &'a serde_json::Value>,
    ) -> Result<Self, String> {
        let mut top: Vec<&serde_json::Value> = Vec::new();
        let mut top_revision = 0;
        for payload in payloads {
            let revision = Self::revision_of(payload).ok_or_else(|| {
                "A session constraints record has no readable revision; use /pin clear to replace it."
                    .to_string()
            })?;
            if revision > top_revision {
                top_revision = revision;
                top.clear();
            }
            if revision == top_revision {
                top.push(payload);
            }
        }
        let mut latest: Option<Self> = None;
        for payload in top {
            let candidate: Self = serde_json::from_value(payload.clone()).map_err(|error| {
                format!(
                    "Invalid session constraints (revision {top_revision}): {error}; use /pin clear to replace them."
                )
            })?;
            candidate.validate().map_err(str::to_string)?;
            match &latest {
                Some(existing) if existing != &candidate => {
                    return Err("Conflicting session constraint revisions; no instructions were silently selected. Use /pin clear to replace them.".into());
                }
                _ => latest = Some(candidate),
            }
        }
        Ok(latest.unwrap_or_default())
    }

    /// Revision for the next write: one above every readable stored revision, valid or not.
    pub fn next_revision<'a>(payloads: impl Iterator<Item = &'a serde_json::Value>) -> u64 {
        payloads
            .filter_map(Self::revision_of)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    fn revision_of(payload: &serde_json::Value) -> Option<u64> {
        payload.get("revision").and_then(serde_json::Value::as_u64)
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ClmInspection {
    pub enabled: bool,
    pub restricted: bool,
    pub paginated_history: bool,
    pub searchable_storage: bool,
    pub notes_bytes: usize,
    /// Actual router exposure from the last model step, not inferred from feature flags.
    pub exposed_tools: Vec<String>,
    pub last_rollover: Option<String>,
    pub server_executable: Option<String>,
    pub package_version: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ContextInspection {
    pub schema_version: u32,
    pub turn_id: String,
    pub captured_at_ms: i64,
    pub active_context_tokens: i64,
    pub auto_compact_scope_tokens: i64,
    pub auto_compact_scope_limit: Option<i64>,
    pub full_context_window_limit: Option<i64>,
    pub remaining_tokens: Option<i64>,
    pub serialized_instruction_bytes: usize,
    pub serialized_history_bytes: usize,
    pub serialized_tool_output_bytes: usize,
    /// Tool definitions are not included in raw conversation history.
    pub tool_definition_bytes: Option<usize>,
    #[serde(default)]
    pub clm: Option<ClmInspection>,
    #[serde(default)]
    pub supports_session_constraints: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VerificationOutcome {
    Succeeded,
    Failed,
    NotRun,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct VerificationRecord {
    pub schema_version: u32,
    pub call_id: String,
    pub turn_id: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub completed_at_ms: i64,
    pub exit_code: i32,
    pub outcome: VerificationOutcome,
    /// Git-visible contents only; absent when capture is unsupported or unstable.
    pub workspace_before: Option<String>,
    pub workspace_after: Option<String>,
}

impl VerificationRecord {
    pub fn freshness(&self, current: Option<&str>) -> &'static str {
        match (
            self.workspace_before.as_deref(),
            self.workspace_after.as_deref(),
            current,
        ) {
            (Some(before), Some(after), Some(current)) if before == after && after == current => {
                "matching Git-visible files"
            }
            (Some(_), Some(_), Some(_)) => "stale (files changed)",
            _ => "unknown (workspace not fully captured)",
        }
    }
}

/// Recognize simple check invocations, never shell expressions such as `echo
/// cargo test` or `cargo test || true`. Runtime exit status remains authoritative.
pub fn is_verification_command(command: &[String]) -> bool {
    let shell = command
        .first()
        .and_then(|program| program.rsplit(['/', '\\']).next());
    let args: Vec<&str> = if command.len() >= 3
        && matches!(shell, Some("sh" | "bash" | "zsh" | "dash" | "ksh"))
        && matches!(command[1].as_str(), "-c" | "-lc")
    {
        // Validate the original script: tokenization would erase newline separators
        // and could mistake a later command's exit status for the check's result.
        if command[2].contains([';', '|', '&', '`', '$', '\n', '\r']) {
            return false;
        }
        command[2].split_whitespace().collect()
    } else {
        command.iter().map(String::as_str).collect()
    };
    if args
        .iter()
        .any(|s| s.contains([';', '|', '&', '`', '$', '\n']))
    {
        return false;
    }
    matches!(
        args.as_slice(),
        ["cargo", "test" | "check" | "clippy", ..]
            | ["bun" | "npm" | "pnpm" | "yarn", "test", ..]
            | [
                "bun" | "npm" | "pnpm" | "yarn",
                "run",
                "test" | "lint" | "typecheck" | "check",
                ..
            ]
            | ["pytest" | "jest" | "vitest", ..]
            | ["python" | "python3", "-m", "pytest" | "unittest", ..]
            | ["go", "test" | "vet", ..]
    )
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HandoffState {
    pub objective: String,
    pub constraints: Vec<String>,
    pub decisions: Vec<String>,
    pub completed_work: Vec<String>,
    pub open_tasks: Vec<String>,
    pub changed_files: Vec<String>,
}

impl HandoffState {
    pub fn is_bounded(&self) -> bool {
        let lists = [
            &self.constraints,
            &self.decisions,
            &self.completed_work,
            &self.open_tasks,
            &self.changed_files,
        ];
        self.objective.chars().count() <= 2_000
            && lists.iter().all(|list| {
                list.len() <= 32 && list.iter().all(|text| text.chars().count() <= 1_000)
            })
            && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= 20_000)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HandoffRecord {
    pub schema_version: u32,
    pub id: String,
    pub source_thread_id: ThreadId,
    pub source_turn_revision: usize,
    pub source_completed_turns: usize,
    pub created_at_ms: i64,
    pub cwd: String,
    /// All fields in this section are model-generated claims, not runtime evidence.
    pub model_state: HandoffState,
    pub summary: String,
    pub next_action: Option<String>,
    /// Runtime records copied from the source thread, never supplied by the recap model.
    #[serde(default)]
    pub verification_evidence: Vec<VerificationRecord>,
    /// Copied from user-authored storage, never from the recap model.
    #[serde(default)]
    pub user_constraints: SessionConstraints,
}

impl HandoffRecord {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.user_constraints.validate()?;
        if self.schema_version != 1 {
            return Err("unsupported handoff version");
        }
        if self.id.is_empty()
            || self.id.len() > 128
            || self.cwd.len() > 4096
            || self.summary.trim().is_empty()
            || self.summary.chars().count() > 12_000
            || self
                .next_action
                .as_ref()
                .is_some_and(|s| s.chars().count() > 2_000)
            || !self.model_state.is_bounded()
            || self.verification_evidence.len() > 5
            || !serde_json::to_vec(&self.verification_evidence)
                .is_ok_and(|bytes| bytes.len() <= 16_000)
            || !serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= 64 * 1024)
        {
            return Err("invalid or oversized handoff record");
        }
        Ok(())
    }

    /// Render from the persisted record, so clients do not maintain a second summary.
    pub fn render(&self) -> String {
        format!(
            "Continue the work from conversation {} using handoff {}. Verify the current workspace before making changes.\n\nThe following is model-generated context, not proof that checks pass on the current files.\n\n{}\n\nStructured state:\n{}\n\nNext steps: {}\n\nRuntime verification evidence (historical outcomes only; freshness must be checked against current files, and absent evidence means unknown):\n{}",
            self.source_thread_id,
            self.id,
            self.summary,
            serde_json::to_string_pretty(&self.model_state).unwrap_or_default(),
            self.next_action
                .as_deref()
                .unwrap_or("Verify the workspace and identify remaining work."),
            serde_json::to_string_pretty(&self.verification_evidence).unwrap_or_default()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_handoff() -> HandoffRecord {
        HandoffRecord {
            schema_version: 1,
            id: "handoff-1".into(),
            source_thread_id: ThreadId::new(),
            source_turn_revision: 1,
            source_completed_turns: 1,
            created_at_ms: 1,
            cwd: "file:///workspace".into(),
            model_state: HandoffState::default(),
            summary: "summary".into(),
            next_action: None,
            verification_evidence: Vec::new(),
            user_constraints: SessionConstraints::default(),
        }
    }

    fn pins(revision: u64, items: &[&str]) -> serde_json::Value {
        json!({ "schema_version": 1, "revision": revision, "items": items })
    }

    #[test]
    fn session_constraints_latest_selects_highest_revision() {
        let payloads = [pins(2, &["b"]), pins(3, &["c"]), pins(1, &["a"])];
        let latest = SessionConstraints::latest(payloads.iter()).unwrap();
        assert_eq!(latest.revision, 3);
        assert_eq!(latest.items, vec!["c".to_string()]);
        assert_eq!(SessionConstraints::next_revision(payloads.iter()), 4);
        assert_eq!(
            SessionConstraints::latest(std::iter::empty()).unwrap(),
            SessionConstraints::default()
        );
        assert_eq!(SessionConstraints::next_revision(std::iter::empty()), 1);
    }

    #[test]
    fn session_constraints_equal_revision_conflict_is_rejected_but_identical_copies_are_not() {
        let conflict = [pins(2, &["a"]), pins(2, &["b"])];
        assert!(SessionConstraints::latest(conflict.iter()).is_err());
        let copies = [pins(2, &["a"]), pins(2, &["a"])];
        assert_eq!(
            SessionConstraints::latest(copies.iter()).unwrap().items,
            vec!["a"]
        );
    }

    #[test]
    fn session_constraints_newer_revision_supersedes_broken_older_ones() {
        let payloads = [
            pins(1, &["a"]),
            pins(1, &["b"]),
            json!({ "schema_version": 9, "revision": 2, "items": [] }),
            pins(3, &[]),
        ];
        assert_eq!(
            SessionConstraints::latest(payloads.iter())
                .unwrap()
                .revision,
            3
        );
        let broken_top = [pins(1, &["a"]), json!({ "revision": 2, "items": "x" })];
        assert!(SessionConstraints::latest(broken_top.iter()).is_err());
        assert_eq!(SessionConstraints::next_revision(broken_top.iter()), 3);
        let unreadable = [pins(5, &["a"]), json!({ "items": [] })];
        assert!(SessionConstraints::latest(unreadable.iter()).is_err());
    }

    #[test]
    fn session_constraints_validation_limits() {
        let valid = |items: Vec<String>| {
            SessionConstraints {
                schema_version: 1,
                revision: 1,
                items,
            }
            .validate()
            .is_ok()
        };
        assert!(valid(vec!["x".repeat(1024)]));
        assert!(!valid(vec!["x".repeat(1025)]));
        assert!(!valid(vec!["  ".into()]));
        assert!(valid(vec!["a".into(); 16]));
        assert!(!valid(vec!["a".into(); 17]));
        assert!(!valid(vec!["x".repeat(1000); 9]));
        assert!(
            !SessionConstraints {
                schema_version: 2,
                revision: 1,
                items: Vec::new()
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn handoff_without_user_constraints_field_still_parses() {
        let record = HandoffRecord {
            user_constraints: SessionConstraints {
                schema_version: 1,
                revision: 4,
                items: vec!["Never publish".into()],
            },
            ..sample_handoff()
        };
        let mut value = serde_json::to_value(&record).unwrap();
        let back: HandoffRecord = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(back.user_constraints.items, vec!["Never publish"]);
        value.as_object_mut().unwrap().remove("user_constraints");
        let legacy: HandoffRecord = serde_json::from_value(value).unwrap();
        assert_eq!(legacy.user_constraints, SessionConstraints::default());
        assert!(legacy.validate().is_ok());
    }

    #[test]
    fn verification_detection_rejects_masked_failures() {
        assert!(!is_verification_command(&[
            "echo".into(),
            "-c".into(),
            "cargo test".into()
        ]));
        for (script, expected) in [
            ("cargo test --lib", true),
            ("cargo test || true", false),
            ("echo cargo test", false),
            ("npm run typecheck", true),
        ] {
            assert_eq!(
                is_verification_command(&["zsh".into(), "-lc".into(), script.into()]),
                expected
            );
        }
    }

    #[test]
    fn verification_detection_rejects_shell_newlines_before_tokenizing() {
        for shell in ["sh", "bash", "zsh", "dash", "ksh", "/bin/bash"] {
            for flag in ["-c", "-lc"] {
                for script in [
                    "cargo test\ntrue",
                    "cargo test\r\ntrue",
                    "cargo test --lib\nexit 0",
                    "npm run typecheck\ntrue",
                    "pytest\ntrue",
                    "cargo test\\\n --lib",
                ] {
                    assert!(
                        !is_verification_command(&[shell.into(), flag.into(), script.into()]),
                        "must not classify {shell} {flag} {script:?} as a single check",
                    );
                }
                assert!(is_verification_command(&[
                    shell.into(),
                    flag.into(),
                    "cargo\ttest --lib".into(),
                ]));
            }
        }
        assert!(!is_verification_command(&[
            "cargo".into(),
            "test\ntrue".into()
        ]));
    }

    #[test]
    fn evidence_requires_matching_before_after_and_current_files() {
        let mut record = VerificationRecord {
            schema_version: 1,
            call_id: "c".into(),
            turn_id: "t".into(),
            command: vec!["cargo".into(), "test".into()],
            cwd: "file:///workspace".into(),
            completed_at_ms: 1,
            exit_code: 0,
            outcome: VerificationOutcome::Succeeded,
            workspace_before: Some("a".into()),
            workspace_after: Some("a".into()),
        };
        assert_eq!(record.freshness(Some("a")), "matching Git-visible files");
        assert!(record.freshness(Some("b")).starts_with("stale"));
        record.workspace_before = Some("b".into());
        assert!(record.freshness(Some("a")).starts_with("stale"));
        record.workspace_before = None;
        assert!(record.freshness(Some("a")).starts_with("unknown"));
    }

    #[test]
    fn state_limits_count_unicode_and_bound_total_payload() {
        let mut state = HandoffState {
            objective: "🚀".repeat(2000),
            ..Default::default()
        };
        assert!(state.is_bounded());
        state.objective.push('x');
        assert!(!state.is_bounded());
        state.objective.clear();
        state.open_tasks = vec!["task".into(); 33];
        assert!(!state.is_bounded());
    }
}
