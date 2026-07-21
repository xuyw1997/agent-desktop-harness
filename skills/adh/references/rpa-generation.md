# RPA draft generation

Generate Robot Framework only from canonical ADH session events. Do not parse
terminal text, screenshots, private driver logs, or ephemeral snapshot IDs as a
substitute for the event stream.

Create a draft from a completed session:

```powershell
adh dev rpa draft --session <session-id> --out workflow.robot --json
adh dev rpa validate --path workflow.robot --json
```

Treat generated output as a draft. Replace transient coordinates and snapshot
indices with stable semantic selectors, parameterize user data, add explicit
assertions, and review every consequential step before execution.

Never retain `element_index` or `snapshot_id` values in a reusable workflow;
they are valid only for the observation that produced them.
