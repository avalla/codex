//! Read-only continuity views backed by the app server's thread store.

use super::App;
use crate::app_event::AppEvent;
use crate::app_server_session::AppServerSession;
use crate::bottom_pane::SelectionItem;
use crate::bottom_pane::SelectionViewParams;
use crate::slash_command::SlashCommand;
use codex_protocol::ThreadId;
use codex_protocol::continuity::*;

impl App {
    pub(super) async fn show_continuity(
        &mut self,
        server: &mut AppServerSession,
        thread_id: ThreadId,
        view: SlashCommand,
    ) {
        let result = self.continuity_report(server, thread_id, view).await;
        match result {
            Ok(report) => self.chat_widget.add_info_message(report, None),
            Err(error) => self
                .chat_widget
                .add_error_message(format!("Could not read continuity data: {error}")),
        }
    }

    async fn continuity_report(
        &mut self,
        server: &mut AppServerSession,
        thread_id: ThreadId,
        view: SlashCommand,
    ) -> color_eyre::Result<String> {
        let attachments = server.continuity_attachments(thread_id).await?;
        match view {
            SlashCommand::Context => {
                let report = attachments
                    .iter()
                    .filter(|a| a.attachment_type == CONTEXT_ATTACHMENT_TYPE)
                    .filter_map(|a| {
                        serde_json::from_value::<ContextInspection>(a.payload.clone()).ok()
                    })
                    .filter(|r| r.schema_version == 1)
                    .max_by_key(|r| r.captured_at_ms);
                let Some(report) = report else {
                    return Ok("Context inspection is available after a turn completes in this build. No measured snapshot is available yet.".into());
                };
                let mut text = render_context(&report);
                let usage = self.chat_widget.token_usage();
                if !usage.is_zero() {
                    text.push_str(&format!("\n\nSession tokens: {} input ({} cached, {} uncached), {} output. Cache hit rate: {:.1}%.",
                        usage.input_tokens, usage.cached_input(), usage.non_cached_input(), usage.output_tokens,
                        100.0 * usage.cached_input() as f64 / usage.input_tokens.max(1) as f64));
                }
                Ok(text)
            }
            SlashCommand::Checks => {
                let mut records = attachments
                    .iter()
                    .filter(|a| a.attachment_type == VERIFICATION_ATTACHMENT_TYPE)
                    .filter_map(|a| {
                        serde_json::from_value::<VerificationRecord>(a.payload.clone()).ok()
                    })
                    .filter(|r| r.schema_version == 1)
                    .collect::<Vec<_>>();
                let mut sources = Vec::new();
                for attachment in &attachments {
                    if attachment.attachment_type == HANDOFF_ATTACHMENT_TYPE
                        && let Some(source) = attachment
                            .payload
                            .get("source_thread_id")
                            .and_then(|v| v.as_str())
                        && source != thread_id.to_string()
                        && !sources.iter().any(|s: &String| s == source)
                    {
                        sources.push(source.to_string());
                    }
                }
                for source in sources {
                    if let Ok(source) = ThreadId::from_string(&source) {
                        records.extend(
                            server
                                .continuity_attachments(source)
                                .await?
                                .into_iter()
                                .filter(|a| a.attachment_type == VERIFICATION_ATTACHMENT_TYPE)
                                .filter_map(|a| {
                                    serde_json::from_value::<VerificationRecord>(a.payload).ok()
                                })
                                .filter(|r| r.schema_version == 1),
                        );
                    }
                }
                if records.is_empty() {
                    return Ok("No runtime check evidence recorded. Checks from older builds, unsupported command forms, or interrupted executions may have no record; this does not mean they passed.".into());
                }
                records.sort_by_key(|r| r.completed_at_ms);
                let cwd =
                    codex_utils_path_uri::PathUri::from_abs_path(&self.config.cwd).to_string();
                // Bound inspection to one current workspace, never all historical paths.
                let fingerprint = if server.uses_remote_workspace()
                    || !self
                        .config
                        .permissions
                        .file_system_sandbox_policy()
                        .has_full_disk_read_access()
                    || !records.iter().any(|record| {
                        record.cwd == cwd
                            && record.workspace_before.is_some()
                            && record.workspace_after.is_some()
                    }) {
                    None
                } else {
                    codex_git_utils::workspace_fingerprint(self.config.cwd.as_path()).await
                };
                let mut output = String::from(
                    "Runtime check evidence (up to 40 recent records per thread). File matching excludes ignored files, dependencies, environment and services.\n",
                );
                for record in records {
                    let current = if record.cwd == cwd {
                        fingerprint.as_deref()
                    } else {
                        None
                    };
                    output.push_str(&format!(
                        "\n{:?} (exit {}) — {}\n  {}\n  cwd: {} · completed: {} ms UTC\n",
                        record.outcome,
                        record.exit_code,
                        record.freshness(current),
                        record.command.join(" "),
                        record.cwd,
                        record.completed_at_ms
                    ));
                }
                Ok(output)
            }
            SlashCommand::Timeline => {
                let thread = server.thread_read(thread_id, false).await?;
                let mut destinations = std::collections::BTreeSet::new();
                let mut output = format!("Session {thread_id}\n");
                if let Some(parent) = thread.forked_from_id {
                    destinations.insert(parent.to_string());
                    output.push_str(&format!("Forked from {parent} — /resume {parent}\n"));
                }
                if let Some(parent) = thread.parent_thread_id {
                    destinations.insert(parent.to_string());
                    output.push_str(&format!("Parent {parent} — /resume {parent}\n"));
                }
                for attachment in attachments
                    .iter()
                    .filter(|a| a.attachment_type == HANDOFF_ATTACHMENT_TYPE)
                {
                    output.push_str(&format!("\nHandoff {}\n", attachment.identity_key));
                    for owner in server.handoff_owners(&attachment.identity_key).await? {
                        if owner != thread_id.to_string() {
                            destinations.insert(owner.to_string());
                        }
                        output.push_str(&format!("  {owner} — /resume {owner}\n"));
                    }
                    if let Ok(record) =
                        serde_json::from_value::<HandoffRecord>(attachment.payload.clone())
                        && record.validate().is_ok()
                    {
                        output.push_str(&format!("Saved model summary: {}\n", record.summary));
                    }
                }
                output.push_str("\n/resume switches conversations; /fork branches the current conversation. Neither restores workspace files.");
                if !destinations.is_empty() {
                    self.chat_widget.show_selection_view(SelectionViewParams {
                        title: Some("Related conversations".into()),
                        subtitle: Some(
                            "Select a conversation to resume; workspace files are unchanged."
                                .into(),
                        ),
                        items: destinations
                            .into_iter()
                            .map(|id| SelectionItem {
                                name: id.clone(),
                                actions: vec![Box::new(move |tx| {
                                    tx.send(AppEvent::ResumeSessionByIdOrName(id.clone()))
                                })],
                                dismiss_on_select: true,
                                ..Default::default()
                            })
                            .collect(),
                        ..SelectionViewParams::picker()
                    });
                }
                Ok(output)
            }
            _ => Ok(String::new()),
        }
    }
}

/// Result of parsing `/pin` arguments against the currently stored pins.
#[derive(Debug, PartialEq, Eq)]
enum PinAction {
    List,
    Save { items: Vec<String>, message: String },
}

/// `current` is the stored pin list, or the reason it could not be read. Only `list`
/// and `clear` work on an unreadable list, so a broken record can always be replaced.
fn parse_pin_command(
    current: &Result<Vec<String>, String>,
    args: &str,
) -> Result<PinAction, String> {
    let args = args.trim();
    let (verb, rest) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
    let rest = rest.trim();
    match verb {
        "" | "list" if rest.is_empty() => Ok(PinAction::List),
        "clear" if rest.is_empty() => Ok(PinAction::Save {
            items: Vec::new(),
            message: "Removed all session pins.".into(),
        }),
        "add" if !rest.is_empty() => {
            let mut items = current.clone()?;
            items.push(rest.to_string());
            Ok(PinAction::Save {
                message: format!("Pinned #{}: {rest}", items.len()),
                items,
            })
        }
        "remove" => {
            let mut items = current.clone()?;
            let index = rest
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=items.len()).contains(n))
                .ok_or_else(|| format!("Usage: /pin remove <1-{}>", items.len()))?;
            let removed = items.remove(index - 1);
            Ok(PinAction::Save {
                items,
                message: format!("Removed pin #{index}: {removed}"),
            })
        }
        _ => {
            Err("Usage: /pin [list] | /pin add <instruction> | /pin remove <n> | /pin clear".into())
        }
    }
}

fn render_pins(items: &[String]) -> String {
    if items.is_empty() {
        return "No session pins. Add one with /pin add <instruction>.".into();
    }
    let mut output = String::from(
        "Session pins (user-authored, re-sent to the model every turn; they do not change permissions):\n",
    );
    for (index, item) in items.iter().enumerate() {
        output.push_str(&format!("\n{}. {item}", index + 1));
    }
    output
}

impl App {
    pub(super) async fn update_session_pins(
        &mut self,
        server: &mut AppServerSession,
        thread_id: ThreadId,
        args: &str,
    ) {
        match self.session_pins_report(server, thread_id, args).await {
            Ok(report) => self.chat_widget.add_info_message(report, None),
            Err(error) => self
                .chat_widget
                .add_error_message(format!("Session pins: {error}")),
        }
    }

    async fn session_pins_report(
        &mut self,
        server: &mut AppServerSession,
        thread_id: ThreadId,
        args: &str,
    ) -> color_eyre::Result<String> {
        let attachments = server.continuity_attachments(thread_id).await?;
        let current = SessionConstraints::latest(
            attachments
                .iter()
                .filter(|a| a.attachment_type == CONSTRAINTS_ATTACHMENT_TYPE)
                .map(|a| &a.payload),
        )
        .map(|c| c.items);
        match parse_pin_command(&current, args).map_err(color_eyre::eyre::Report::msg)? {
            PinAction::List => current
                .map(|items| render_pins(&items))
                .map_err(color_eyre::eyre::Report::msg),
            PinAction::Save { items, message } => {
                let saved = server.save_session_constraints(thread_id, &items).await?;
                Ok(format!(
                    "{message}\nApplies from the next turn.\n\n{}",
                    render_pins(&saved.items)
                ))
            }
        }
    }
}

fn render_context(r: &ContextInspection) -> String {
    let number = |v: Option<i64>| v.map_or_else(|| "unavailable".to_string(), |v| v.to_string());
    let mut output = render_context_sizes(r, number);
    if let Some(clm) = &r.clm {
        output.push_str(&format!(
            "\n\nCLM: {} (restricted: {}, paginated history: {}, searchable storage: {})\nExposed CLM tools: {}\nSaved notes: {} bytes\nLast rollover: {}\nServer: {} {}",
            if clm.enabled { "enabled" } else { "disabled" },
            clm.restricted,
            clm.paginated_history,
            clm.searchable_storage,
            if clm.exposed_tools.is_empty() { "none".to_string() } else { clm.exposed_tools.join(", ") },
            clm.notes_bytes,
            clm.last_rollover.as_deref().unwrap_or("none in this process"),
            clm.package_version,
            clm.server_executable.as_deref().unwrap_or("unknown executable"),
        ));
    }
    if r.supports_session_constraints {
        output.push_str("\nSession pins: supported (/pin)");
    }
    output
}

fn render_context_sizes(r: &ContextInspection, number: impl Fn(Option<i64>) -> String) -> String {
    format!(
        "Context snapshot at completed turn {} ({} ms UTC)\nRuntime active tokens: {} (may include local runtime estimates)\nAuto-compact scope: {} / {}\nEffective context window: {}\nRemaining before limit: {}\n\nSerialized context sizes (bytes, NOT token counts):\nInstructions: {}\nHistory and tool calls: {}\nTool outputs: {}\nTool/MCP definitions: {}\n\nComponent byte sizes do not sum to runtime tokens. This snapshot is not live during a running turn.",
        r.turn_id,
        r.captured_at_ms,
        r.active_context_tokens,
        r.auto_compact_scope_tokens,
        number(r.auto_compact_scope_limit),
        number(r.full_context_window_limit),
        number(r.remaining_tokens),
        r.serialized_instruction_bytes,
        r.serialized_history_bytes,
        r.serialized_tool_output_bytes,
        r.tool_definition_bytes.map_or_else(
            || "not exposed by this snapshot".to_string(),
            |v| v.to_string()
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn save(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn pin_commands_edit_the_stored_list() {
        let current = Ok(save(&["a", "b"]));
        assert_eq!(parse_pin_command(&current, ""), Ok(PinAction::List));
        assert_eq!(parse_pin_command(&current, " list "), Ok(PinAction::List));
        let Ok(PinAction::Save { items, .. }) = parse_pin_command(&current, "add  never publish ")
        else {
            panic!("add should save");
        };
        assert_eq!(items, save(&["a", "b", "never publish"]));
        let Ok(PinAction::Save { items, .. }) = parse_pin_command(&current, "remove 1") else {
            panic!("remove should save");
        };
        assert_eq!(items, save(&["b"]));
        assert!(parse_pin_command(&current, "remove 3").is_err());
        assert!(parse_pin_command(&current, "remove x").is_err());
        assert!(parse_pin_command(&current, "add").is_err());
        assert!(parse_pin_command(&current, "clear now").is_err());
        assert!(parse_pin_command(&current, "bogus").is_err());
    }

    #[test]
    fn clear_recovers_an_unreadable_pin_list_but_edits_do_not_guess() {
        let broken: Result<Vec<String>, String> = Err("conflict".into());
        assert_eq!(
            parse_pin_command(&broken, "clear"),
            Ok(PinAction::Save {
                items: Vec::new(),
                message: "Removed all session pins.".into()
            })
        );
        assert_eq!(parse_pin_command(&broken, "add x"), Err("conflict".into()));
        assert_eq!(
            parse_pin_command(&broken, "remove 1"),
            Err("conflict".into())
        );
    }
}
