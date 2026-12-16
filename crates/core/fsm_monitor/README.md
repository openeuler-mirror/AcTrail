# fsm_monitor

Pure-Rust core for behavioural analysis of AcTrail traces, ported from the
`experimental/agent_fsm` prototype (arXiv:2608.23670).

It provides:

- activity extraction `phi` (`category` / `kind` / `tool` / `command`), one
  step per tool-call intent;
- streaming automaton training — the last-activity merge makes the transition
  target equal to its symbol, so the directly-follows automaton is built from
  unigram and pair counts without a prefix tree;
- rare-transition filtering (step 3 of the paper);
- `P(a | q)` with additive smoothing;
- a per-trace cycle-rate / surprise monitor;
- offline per-trace reports used to pick behavioural scenarios.

The crate performs no I/O and does not run threads. It is **not** part of the
recording path.

## CLI

Models are stored in a dedicated SQLite database, by default
`/var/lib/actrail/analysis/fsm.sqlite`:

```bash
# Train from the local observation store (read-only).
actrailviewer fsm train

# Inspect the active model.
actrailviewer fsm show

# Predict the next activity.
actrailviewer fsm predict --prefix cmd:agent --top-k 5

# Replay one trace through the monitor.
actrailviewer fsm monitor --trace-id 42

# Per-trace fitness / cycle-rate / surprise report.
actrailviewer fsm report --trace-name SWE-opencode
```

All commands accept `--fsm-db`, `--storage-path`, `--storage-config`,
`--config`, and `--output-format table|json`.

## Guarantees

- Without the rare filter, training fitness is exactly `1.0`: every observed
  adjacent pair is a transition.
- State count is `|A| + 1` (one state per activity plus `init`).
- The monitor keeps O(alphabet) state per active trace; cycle-rate needs no
  trained model.
