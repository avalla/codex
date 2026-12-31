# Avalla Codex vs. OpenAI Codex

This fork extends the Codex CLI for work that spans several context windows
or chats. It changes how the CLI manages history and displays evidence.
It uses your configured model and provider.

This comparison covers the [OpenAI source snapshot](https://github.com/openai/codex/commit/27fcd7cbedd7efd63fd704bd01a0cfe1d7b85a26)
and [the fork's main branch at publication](https://github.com/avalla/codex/commit/89bf4004ea9ea47722a659ec7daf142f04a0b39e).
Later upstream releases may differ.

## What changes in daily use?

| Task | OpenAI snapshot | What the fork adds |
| --- | --- | --- |
| Continue a long investigation | Resume a saved thread or fork it. | `/handoff` creates a linked chat with a summary. `/timeline` lets you navigate handoffs and fork ancestry. |
| Keep recent work intact | `/compact` summarizes the conversation. | `/compact 3` summarizes older history while keeping the last three complete user turns and their tool history. You can choose 1–100 turns. |
| Check whether evidence is current | Review earlier command output in the conversation. | `/checks` shows saved checks and workspace freshness. Rerun stale checks before relying on them. |
| Inspect the context window | Use the CLI's context indicators. | `/context` shows a snapshot from the last completed turn and the compaction limits. Window occupancy and cumulative token traffic are different measurements. |
| Reload installed plugins | Browse installed plugins. | `/plugins reload` refreshes loaded configuration and plugin caches for subsequent turns. It does not download updates. |

The fork also supports [configured language servers](config.md#language-servers-in-this-fork)
for diagnostics, definitions, references and rename previews. Applying a rename
still follows the normal patch approval path.

## Optional local context rollover

Build the CLI from this checkout using the [build instructions](install.md).
The upstream installers in the README install OpenAI's build. Start the
fork binary with `--enable clm` to opt in. If you connect to an explicit
app server, that server must support the fork's tools too.

With CLM enabled, the model can save working notes and retrieve older
messages or tool output from the session journal. At 75% of the effective
context budget it receives a reminder to update its notes. Notes can be
incomplete or stale and never grant permission.

Automatic maintenance and plain `/compact` first try a local rollover.
It preserves the latest notes, user authorization, client instructions,
explicitly retained outputs and recent history with a target of 4,000
estimated tokens. Tool calls stay paired with their results. A successful
rollover avoids a summarization request. Missing notes, incomplete tool
calls, insufficient space savings or unavailable searchable history can
trigger ordinary compaction instead. The original transcript remains on
disk. Selective `/compact N` still uses summarization.

See [CLM storage and limits](clm.md), the [command guide](slash_commands.md)
and [implementation details](session-continuity-implementation.md).

## What the token benchmarks tell us

The [benchmark report](token-benchmark.md) compares **experimental builds**
against official Codex CLI 0.177.4. The Lite build folds repeated lines
before truncating long command output. These results apply to the tested
binaries. Building the main branch does not reproduce Lite.

| Synthetic task | Official | Lite with CLM | Change |
| --- | ---: | ---: | ---: |
| Short file | 17,521 | 18,299 | +4.4% |
| Log with unique lines | 19,598 | 20,385 | +4.0% |
| Eight repetitive logs | 135,917 | 89,208 | −34.4% |

These are median estimated request tokens across three runs per task.
The real CLIs talked to a local simulated responder. In the eight-log
case, Lite preserved every middle error marker in all three runs. Short
tasks incurred extra overhead from CLM instructions and tool definitions.
The test did not exercise automatic rollover or measure provider billing,
cache hits or coding quality.
