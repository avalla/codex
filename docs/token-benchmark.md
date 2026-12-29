# Local token benchmark

## What was measured

We ran 60 isolated CLI sessions on macOS arm64 with a loopback HTTP
responder. Each session reads synthetic logs under a read-only sandbox.
The responder requests a 2,048-token output limit per file and returns a
fixed answer. The script checks the start and end of every file and records
whether the middle error survived in every mixed log.

Each cell is the median of three runs. For each run we encode the normalized
JSON for instructions, tool definitions and input using o200k_base, then
sum across requests. This counts reused context again. The local responder
does not measure cache hits, billing, answer quality or long-session rollover.

## Run the [benchmark script](../scripts/benchmark_tokens.py)

Set OFFICIAL and FORK to executable paths. For the recorded comparison
OFFICIAL was the npm package @openai/codex@0.177.4-darwin-arm64. PREVIOUS
was the local Efficiency build and FORK was Lite, which shortened the CLM
instructions and moved the detailed checklist to the 75% reminder. Both
were local builds based on [eaada83174](https://github.com/avalla/codex/commit/eaada831747a595972501a2e50983ee028e06a6b).
Their exact binaries are identified by SHA-256 in the samples and are not
distributed here. Building main will give a different comparison.

Run from the repository root with uv. Omit the entire --previous option
to compare only the official CLI and your fork with CLM off and on. The
first run downloads tiktoken and its vocabulary. No API key is required.

```sh
uv run --script scripts/benchmark_tokens.py --official "$OFFICIAL" \
  --previous "$PREVIOUS" --fork "$FORK" --runs 3 > results.jsonl
```

## Isolated rerun with shorter CLM guidance

The benchmark now disables hooks explicitly, uses a system-only PATH,
runs /bin/cat without a login shell and rejects requests containing lean-ctx
markers. It does not change the invoking shell or global Codex settings.
The earlier run used temporary homes but inherited PATH.

[Isolated samples and executable hashes](token-benchmark-lite.jsonl) cover
three runs per cell on macOS arm64. Values are median normalized request
tokens summed across two requests, or nine for the eight-file sequence.

| Fixture | Official 0.177.4 | Efficiency + CLM | Lite without CLM | Lite + CLM |
|---|---:|---:|---:|---:|
| Short | 17521 | 18873 | 17520 | 18299 |
| Repeated | 18936 | 18869 | 17524 | 18288 |
| Unique | 19598 | 20967 | 19615 | 20385 |
| Mixed | 18939 | 18887 | 17548 | 18325 |
| Eight mixed files | 135917 | 91785 | 85779 | 89208 |

CLM overhead on the short fixture fell from 1353 to 779 relative to the
no-CLM control. Lite with CLM used 2.8% less than Efficiency with CLM on
the sequence. Both forks preserved every middle marker in the sequence.
The official CLI failed the all-markers check on all three runs.
This trace exercises history growth, not automatic rollover. It uses
ephemeral threads and a simulated responder, so it cannot establish cache
hits, billed usage, model quality or savings on real projects.

## Historical run before explicit hook isolation

This older table uses different labels. Previous refers to the original fork
and Fork refers to Efficiency. The current script adds the sequence case
and stricter isolation, so it will not reproduce the historical setup exactly.

The recorded run used macOS arm64, npm @openai/codex@0.177.4-darwin-arm64,
the fork at eaada83174 and its local efficiency build. Both fork binaries
report the same version. See [samples and executable hashes](token-benchmark.jsonl).

Each CLI runs in an isolated temporary home with a read-only sandbox.
The local HTTP fixture sends one cat command with a 2048-token output
limit and a fixed final answer. Each run must receive two requests, finish
successfully and preserve the first and last markers. The mixed log also
tests whether the middle failure reaches the second request.

Median o200k_base token counts over three runs per cell, summed across
the two requests for normalized JSON containing instructions, tools and input.

| Fixture | Official | Previous + CLM | Fork | Fork + CLM |
|---|---:|---:|---:|---:|
| Short | 17512 | 18825 | 17506 | 18852 |
| Repeated | 18927 | 20223 | 17492 | 18863 |
| Unique | 19594 | 20902 | 19605 | 20950 |
| Mixed | 18927 | 20223 | 17531 | 18873 |
| Sum of medians | 74960 | 80173 | 72134 | 77538 |

The new fork retained the middle failure in all six mixed runs. The other
two binaries missed it in all six. With CLM on, the repeated tool output
alone fell from 1488 to 65 tokens compared with official. The larger CLM
instructions and tool definitions offset much of that gain in short traces.

This synthetic mix weights each fixture equally. Paths, IDs and timings can
vary. Counts are serialization proxies, not provider usage or cost. No live
inference, prompt caching, rollover, wait behavior or task correctness is
measured. Use matched long tasks and acceptance tests before extrapolating.
