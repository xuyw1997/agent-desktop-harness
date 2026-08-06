# Action and cell diagnostics

ADH records execution facts and exposes a short path to them. It does not decide
the UI-specific cause of a failure or choose the recovery strategy for the
agent.

Use the evidence in this order:

1. Read the failed result's `status`, `error`, `completed_action_count`,
   `partial_effects`, and `diagnostics.event_excerpt`.
2. Inspect the ArtifactRefs in `diagnostics.artifacts` that bear on the current
   question. A screenshot, tree, or Observation is supporting evidence, not a
   separate execution history.
3. If the bounded excerpt is insufficient, read the canonical JSONL segment or
   segments named by `diagnostics.log_ref`. Filter by `execution_id`, `cell_id`,
   `event_id`, and `parent_event_id` rather than scanning unrelated runs.
4. Use Doctor, driver, worker, installation, or crash evidence only when the
   observed facts concern those infrastructure layers.

`event_excerpt` contains unchanged canonical events selected by execution
identity and parent-child relationships. It may omit older events because it is
bounded, and absence from the excerpt is not proof that an event did not occur.
The `log_ref` JSONL remains the complete execution fact source.

Interpret protocol fields narrowly:

- `error.code`, `message`, `retryable`, `recovery`, and `details` are facts
  emitted by the failing component. A `recovery` value is a mechanism-level hint,
  not proof of the business or UI cause.
- `action.start`, `action.end`, `action.error`, and timeout events establish what
  ADH attempted and what the provider returned. Dispatch path, fallback, focus,
  verification, target, and duration fields are observations, not instructions.
- `stale_element` and `stale_observation` establish that the referenced snapshot
  identity is unsafe to reuse. They do not prescribe a semantic action, a point
  action, or a particular retry count.
- `partial_effects=true` means completed child actions remain real. Reconcile
  those effects before deciding whether any portion should run again.
- `policy_denied` and `permission_denied` are boundaries. Do not bypass them.

After reading the available facts, inspect the actual current desktop state when
the prior state is no longer established, form the smallest testable hypothesis,
and continue only the unfinished work. Do not convert a failed cell to success or
blindly replay the full cell.

For an infrastructure-class failure only, these commands provide additional
runtime facts:

```powershell
adh doctor --json
adh status --json
adh windows driver-status --json
```

The driver automatically chooses and records its dispatch path. There is no
public `path_hint`; do not force a native path or call the driver protocol
directly.
