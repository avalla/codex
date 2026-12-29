# Slash commands

For an overview of Codex CLI slash commands, see [this documentation](https://developers.openai.com/codex/cli/slash-commands).

## Reloading plugins in this fork

Use `/plugins reload` after changing installed plugin files or configuration.
It clears plugin and skill caches and reloads user configuration for loaded
threads, including hooks and MCP runtimes. Changes apply to subsequent turns;
an active turn keeps its captured configuration. Plugin and connector suggestions
are refreshed after the reload request succeeds. This does not download plugin
updates. Use `/plugins` to browse installed plugins.

## Session continuity in this fork

| Command      | What it does                                                                                                                                      |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/handoff`   | Starts a new chat with a summary of the current chat and links the two.                                                                           |
| `/checks`    | Shows recorded check results and whether they still match the current workspace.                                                                  |
| `/context`   | Shows context usage as of the last completed turn.                                                                                                |
| `/timeline`  | Shows fork ancestry and handoff links, and lets you open a related chat.                                                                          |
| `/compact N` | Summarizes older history in the current chat and keeps the last `N` complete user turns, including their tool history. Use a value from 1 to 100. |

After a completed turn, `/context` also shows session input and output tokens,
cached and uncached input, and the share of input served from cache. These
cumulative counts are separate from the size of the active context window.

The terminal warns once per turn after three consecutive live usage updates
each report at least 16,000 input tokens with less than 10% cached. Duplicate
totals and replayed events are ignored. Low reuse can also reflect fresh data
or a provider that omits cache metrics. Check for repeated file reads and
large tool outputs before deciding whether to compact. The warning uses
local counters and never triggers compaction.

Run `/handoff` after the current turn finishes. The original chat remains
available through `/resume`. If you change chats, start another turn, or add a
draft while the summary is being generated, Codex cancels the automatic transfer.
Cloud conversations do not support `/handoff`.

Use `/compact` without an argument to compact using the default policy.
See [Configuration](config.md#automatic-compaction) for automatic compaction
and [Session continuity](session-continuity-implementation.md) for details on
what the commands preserve.
